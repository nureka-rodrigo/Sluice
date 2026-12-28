//! Whether a program's file carries a publisher's signature, and whose.
//! Windows checks it with what it holds already: nothing is asked of the
//! network. Linux has packages instead (`package.rs`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use serde::Serialize;

// Only Windows tells the last kinds apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Signature {
    Signed,
    Unsigned,
    /// Signed, and not the file that was signed.
    Broken,
    /// Signed by someone this PC has been told not to trust.
    Untrusted,
    /// Signed by someone this PC holds no certificate for. Windows may only
    /// not have fetched it yet.
    Unconfirmed,
    /// Could not tell, so nothing is said.
    Unknown,
}

impl Signature {
    /// What to tell the user, when there is something to tell.
    pub fn note(self) -> Option<&'static str> {
        match self {
            Self::Unsigned if cfg!(not(windows)) => {
                Some("It is not from a package of this system.")
            }
            Self::Broken if cfg!(not(windows)) => {
                Some("Its file has changed since it was installed.")
            }
            Self::Unsigned => Some("It is not signed by a publisher."),
            Self::Broken => Some("Its file has changed since it was signed."),
            Self::Untrusted => Some("It is signed by a publisher Windows does not trust."),
            Self::Unconfirmed => Some("Windows could not confirm who signed it."),
            Self::Signed | Self::Unknown => None,
        }
    }
}

/// What Windows says of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub signature: Signature,
    /// The name on the certificate, for a signature that is sound.
    pub by: Option<String>,
}

impl From<Signature> for Checked {
    fn from(signature: Signature) -> Self {
        Self {
            signature,
            by: None,
        }
    }
}

/// What the page is told of who made a program.
#[derive(Debug, Default, Serialize)]
pub struct Publisher {
    by: Option<String>,
    note: Option<&'static str>,
}

impl From<Checked> for Publisher {
    fn from(checked: Checked) -> Self {
        Self {
            note: checked.signature.note(),
            by: checked.by,
        }
    }
}

/// The most answers kept.
const KEPT: usize = 500;

/// Answers already worked out, by path, with the size and time of the file
/// they were worked out from.
type Known = HashMap<String, (u64, SystemTime, Checked)>;
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

/// `X:\...` on a drive of this PC, reached through no link. Looking at
/// anything else could ask another computer for it.
#[cfg(windows)]
fn on_this_pc(path: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_REMOTE: u32 = 4;

    let b = path.as_bytes();
    if !(b.len() > 3 && b[0].is_ascii_alphabetic() && &b[1..3] == br":\") {
        return false;
    }
    let root = [u16::from(b[0]), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: `root` ends in a NUL.
    if unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOTE {
        return false;
    }
    // From the drive down, so that nothing is asked for behind a link.
    let mut steps: Vec<&Path> = Path::new(path).ancestors().collect();
    steps.reverse();
    steps
        .iter()
        .all(|step| !std::fs::symlink_metadata(step).is_ok_and(|m| m.is_symlink()))
}

#[cfg(target_os = "linux")]
use crate::package::is_here as on_this_pc;

/// A file kept online, which reading would download.
#[cfg(windows)]
fn online_only(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // Offline, recall on open and recall on data access.
    meta.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

#[cfg(not(windows))]
fn online_only(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Check the program at `path`. Reads the whole file the first time.
pub fn check(path: &str) -> Checked {
    // A packaged app or game is signed as a package, not file by file.
    let lower = path.to_ascii_lowercase();
    let packaged = lower.contains(r"\windowsapps\") || lower.contains(r"\xboxgames\");
    if packaged || !on_this_pc(path) {
        return Signature::Unknown.into();
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return Signature::Unknown.into();
    };
    if online_only(&meta) {
        return Signature::Unknown.into();
    }
    let now = (
        meta.len(),
        meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
    );
    let known = || {
        KNOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some((len, at, answer)) = known().get(path) {
        if (*len, *at) == now {
            return answer.clone();
        }
    }
    let answer = verify(Path::new(path));
    // A file that was locked may be readable next time.
    if answer.signature != Signature::Unknown {
        let mut known = known();
        if known.len() >= KEPT {
            known.clear();
        }
        known.insert(path.to_owned(), (now.0, now.1, answer.clone()));
    }
    answer
}

/// One file is read at a time: there can be many, and large ones.
static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

async fn publisher(path: String) -> Option<Publisher> {
    let _turn = GATE.acquire().await.ok()?;
    tauri::async_runtime::spawn_blocking(move || check(&path).into())
        .await
        .ok()
}

/// What to say of the program at `path`, if anything.
pub async fn note(path: String) -> Option<&'static str> {
    publisher(path).await?.note
}

/// Who made a program, for its page and for the alert that names it. Only a
/// program on this PC is looked at, as for its icon.
#[tauri::command]
pub async fn app_signature(app: String) -> Publisher {
    if !crate::icons::is_allowed_path(&app) {
        return Publisher::default();
    }
    publisher(app).await.unwrap_or_default()
}

#[cfg(target_os = "linux")]
use crate::package::verify;

#[cfg(windows)]
fn verify(path: &Path) -> Checked {
    use windows_sys::Win32::Foundation::{
        CERT_E_REVOKED, CERT_E_UNTRUSTEDROOT, TRUST_E_BAD_DIGEST, TRUST_E_EXPLICIT_DISTRUST,
        TRUST_E_NOSIGNATURE, TRUST_E_SUBJECT_FORM_UNKNOWN,
    };

    let (code, by) = ask_windows(path);
    let signature = match code {
        0 => Signature::Signed,
        TRUST_E_BAD_DIGEST => Signature::Broken,
        CERT_E_REVOKED | TRUST_E_EXPLICIT_DISTRUST => Signature::Untrusted,
        CERT_E_UNTRUSTEDROOT => Signature::Unconfirmed,
        // Most of Windows' own files are signed by way of a catalog.
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN => match listing(path) {
            Listing::In(catalog) => {
                return Checked {
                    signature: Signature::Signed,
                    // A catalog is a signed file itself.
                    by: catalog.and_then(|catalog| ask_windows(&catalog).1),
                };
            }
            Listing::Nowhere => Signature::Unsigned,
            Listing::Unknown => Signature::Unknown,
        },
        _ => Signature::Unknown,
    };
    Checked { signature, by }
}

/// What Windows answers for the signature a file carries, and whose it is when
/// it is sound.
#[cfg(windows)]
fn ask_windows(path: &Path) -> (i32, Option<String>) {
    use std::os::windows::ffi::OsStrExt;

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
    // until the state is closed below. The name is read before that.
    unsafe {
        let code = WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        );
        let by = (code == 0).then(|| signer(data.hWVTStateData)).flatten();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut action,
            std::ptr::from_mut(&mut data).cast(),
        );
        (code, by)
    }
}

/// The name on the certificate of the first signer.
///
/// # Safety
/// `state` is what `WinVerifyTrust` left, and is not closed yet.
#[cfg(windows)]
unsafe fn signer(state: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{
        CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE,
    };
    use windows_sys::Win32::Security::WinTrust::{
        WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    };

    // SAFETY: each pointer is Windows' own, checked, and lives as long as the
    // state does. The length given is that of `name`.
    unsafe {
        let checked = WTHelperProvDataFromStateData(state);
        if checked.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(checked, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        if certificate.is_null() || (*certificate).pCert.is_null() {
            return None;
        }
        let mut name = [0u16; 256];
        let len = CertGetNameStringW(
            (*certificate).pCert,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            std::ptr::null(),
            name.as_mut_ptr(),
            name.len() as u32,
        );
        // The length counts the NUL at the end.
        let text = String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)]);
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    }
}

/// Where Windows' catalogs of signed files have a file.
#[cfg(windows)]
enum Listing {
    /// In this one, when it can be named.
    In(Option<std::path::PathBuf>),
    Nowhere,
    /// Could not be looked up.
    Unknown,
}

#[cfg(windows)]
fn listing(path: &Path) -> Listing {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Cryptography::Catalog::{
        CryptCATAdminAcquireContext2, CryptCATAdminCalcHashFromFileHandle2,
        CryptCATAdminEnumCatalogFromHash, CryptCATAdminReleaseCatalogContext,
        CryptCATAdminReleaseContext, CryptCATCatalogInfoFromContext, CATALOG_INFO,
    };

    let Ok(file) = std::fs::File::open(path) else {
        return Listing::Unknown;
    };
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
            return Listing::Unknown;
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
            let found = if hashed {
                let catalog = CryptCATAdminEnumCatalogFromHash(
                    admin,
                    hash.as_ptr(),
                    len,
                    0,
                    std::ptr::null_mut(),
                );
                if catalog != 0 {
                    let mut info = CATALOG_INFO {
                        cbStruct: size_of::<CATALOG_INFO>() as u32,
                        ..Default::default()
                    };
                    let named = CryptCATCatalogInfoFromContext(catalog, &mut info, 0) != 0;
                    CryptCATAdminReleaseCatalogContext(admin, catalog, 0);
                    let name = info.wszCatalogFile;
                    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                    Listing::In(named.then(|| std::ffi::OsString::from_wide(&name[..len]).into()))
                } else if GetLastError() == ERROR_NOT_FOUND {
                    Listing::Nowhere
                } else {
                    // The catalog service being off is not "not listed".
                    Listing::Unknown
                }
            } else {
                Listing::Unknown
            };
            CryptCATAdminReleaseContext(admin, 0);
            found
        };
        if !matches!(found, Listing::Nowhere) {
            return found;
        }
    }
    Listing::Nowhere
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
        let found = check(path.to_str().unwrap());
        assert_eq!((found.signature, found.by), (Signature::Unsigned, None));
    }

    #[test]
    fn a_signed_program_names_who_signed_it() {
        // The kernel carries its own signature, the others are in a catalog.
        for file in ["ntoskrnl.exe", "notepad.exe", "svchost.exe"] {
            let found = check(&system(&format!(r"System32\{file}")));
            assert_eq!(found.signature, Signature::Signed, "{file}");
            let by = found.by.unwrap_or_default();
            assert!(by.starts_with("Microsoft Windows"), "{file}: {by:?}");
        }
    }

    #[test]
    fn the_page_is_told_a_name_or_a_note() {
        let signed = Checked {
            signature: Signature::Signed,
            by: Some("Contoso".into()),
        };
        assert_eq!(
            serde_json::to_string(&Publisher::from(signed)).unwrap(),
            r#"{"by":"Contoso","note":null}"#
        );
        let unsigned = Checked {
            signature: Signature::Unsigned,
            by: None,
        };
        assert_eq!(
            serde_json::to_string(&Publisher::from(unsigned)).unwrap(),
            r#"{"by":null,"note":"It is not signed by a publisher."}"#
        );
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
        assert_eq!((found.signature, found.by), (Signature::Broken, None));
    }

    #[test]
    fn nothing_is_said_of_what_cannot_be_read() {
        for path in [r"c:\no\such\file.exe", r"\\server\share\a.exe"] {
            assert_eq!(check(path).signature, Signature::Unknown, "{path}");
        }
        for path in [
            "//localhost/c$/Windows/notepad.exe",
            r"/\localhost\c$\Windows\notepad.exe",
            r"\??\UNC\localhost\c$\Windows\notepad.exe",
        ] {
            assert!(!on_this_pc(path), "{path}");
        }
        assert_eq!(Signature::Unknown.note(), None);
    }
}
