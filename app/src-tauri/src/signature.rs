//! Whether a program's file carries a publisher's signature. Windows checks it
//! with what it holds already: nothing is asked of the network.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signature {
    Signed,
    Unsigned,
    /// Signed, and not the file that was signed.
    Broken,
    /// Signed by someone this PC does not trust.
    Untrusted,
    /// Could not tell, so nothing is said.
    Unknown,
}

impl Signature {
    /// What to tell the user, when there is something to tell.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::Unsigned => Some("It is not signed by a publisher."),
            Self::Broken => Some("Its file has changed since it was signed."),
            Self::Untrusted => Some("It is signed by a publisher Windows does not trust."),
            Self::Signed | Self::Unknown => None,
        }
    }
}

/// The most answers kept.
const KEPT: usize = 500;

/// Answers already worked out, by path, with the size and time of the file
/// they were worked out from.
type Known = HashMap<String, (u64, SystemTime, Signature)>;
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

/// Check the program at `path`. Reads the whole file the first time.
pub fn check(path: &str) -> Signature {
    // A file on another computer would be fetched over the network. A packaged
    // app's files are signed as a package, not one by one.
    if path.starts_with(r"\\") || path.to_ascii_lowercase().contains(r"\windowsapps\") {
        return Signature::Unknown;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return Signature::Unknown;
    };
    let now = (
        meta.len(),
        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    );
    let known = || {
        KNOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some(&(len, at, answer)) = known().get(path) {
        if (len, at) == now {
            return answer;
        }
    }
    let answer = verify(Path::new(path));
    let mut known = known();
    if known.len() >= KEPT {
        known.clear();
    }
    known.insert(path.to_owned(), (now.0, now.1, answer));
    answer
}

/// What to say of the program at `app`, if anything.
#[tauri::command]
pub async fn app_signature(app: String) -> Option<&'static str> {
    tauri::async_runtime::spawn_blocking(move || check(&app).note())
        .await
        .ok()
        .flatten()
}

#[cfg(not(windows))]
fn verify(_path: &Path) -> Signature {
    Signature::Unknown
}

#[cfg(windows)]
fn verify(path: &Path) -> Signature {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Foundation::{
        CERT_E_CHAINING, CERT_E_UNTRUSTEDROOT, TRUST_E_BAD_DIGEST, TRUST_E_EXPLICIT_DISTRUST,
        TRUST_E_NOSIGNATURE, TRUST_E_SUBJECT_FORM_UNKNOWN,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
        WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE,
        WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` points at `file`, which points at `wide`, and all live
    // until the state is closed below.
    let code = unsafe {
        let code = WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        );
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        );
        code
    };
    match code {
        0 => Signature::Signed,
        TRUST_E_BAD_DIGEST => Signature::Broken,
        CERT_E_UNTRUSTEDROOT | CERT_E_CHAINING | TRUST_E_EXPLICIT_DISTRUST => Signature::Untrusted,
        // Most of Windows' own files are signed by way of a catalog.
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN => match in_a_catalog(path) {
            Some(true) => Signature::Signed,
            Some(false) => Signature::Unsigned,
            None => Signature::Unknown,
        },
        _ => Signature::Unknown,
    }
}

/// Whether one of the catalogs Windows holds lists this file. `None` when that
/// could not be looked up.
#[cfg(windows)]
fn in_a_catalog(path: &Path) -> Option<bool> {
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Security::Cryptography::Catalog::{
        CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
        CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
        CryptCATAdminReleaseContext,
    };

    let file = std::fs::File::open(path).ok()?;
    // Catalogs list files by one of two hashes.
    for algorithm in ["SHA256", "SHA1"] {
        let name: Vec<u16> = algorithm.encode_utf16().chain([0]).collect();
        let mut admin = 0isize;
        // SAFETY: `name` ends in a NUL, and `admin` is released below.
        let ok = unsafe {
            CryptCATAdminAcquireContext2(
                &mut admin,
                std::ptr::null(),
                name.as_ptr(),
                std::ptr::null(),
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        let mut hash = [0u8; 64];
        let mut len = hash.len() as u32;
        // SAFETY: the handle is of the open `file`, and `len` is the size of
        // `hash`. The catalog found, if any, is released with `admin`.
        let found = unsafe {
            let hashed = CryptCATAdminCalcHashFromFileHandle2(
                admin,
                file.as_raw_handle(),
                &mut len,
                hash.as_mut_ptr(),
                0,
            ) != 0;
            let catalog = if hashed {
                CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), len, 0, std::ptr::null_mut())
            } else {
                0
            };
            if catalog != 0 {
                CryptCATAdminReleaseCatalogContext(admin, catalog, 0);
            }
            CryptCATAdminReleaseContext(admin, 0);
            hashed.then_some(catalog != 0)
        };
        if found? {
            return Some(true);
        }
    }
    Some(false)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn system(file: &str) -> String {
        let windows = std::env::var("SystemRoot").unwrap();
        format!(r"{windows}\{file}")
    }

    #[test]
    fn a_build_of_this_test_is_not_signed() {
        let path = std::env::current_exe().unwrap();
        assert_eq!(check(path.to_str().unwrap()), Signature::Unsigned);
    }

    #[test]
    fn windows_own_programs_are_signed() {
        assert_eq!(check(&system(r"System32\notepad.exe")), Signature::Signed);
        assert_eq!(check(&system(r"System32\svchost.exe")), Signature::Signed);
    }

    #[test]
    fn a_signed_file_that_was_changed_is_told_apart() {
        let dir = std::env::temp_dir().join(format!("sluice-signature-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("changed.exe");
        // The kernel carries its own signature.
        let mut bytes = std::fs::read(system(r"System32\ntoskrnl.exe")).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        std::fs::write(&path, bytes).unwrap();
        let found = check(path.to_str().unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, Signature::Broken);
    }

    #[test]
    fn nothing_is_said_of_what_cannot_be_read() {
        assert_eq!(check(r"c:\no\such\file.exe"), Signature::Unknown);
        assert_eq!(check(r"\\server\share\a.exe"), Signature::Unknown);
        assert_eq!(Signature::Unknown.note(), None);
    }
}
