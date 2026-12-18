//! The data folder: the history database and the logs. It belongs to the
//! daemon, so on Windows it is locked to SYSTEM and Administrators. The GUI
//! reads history through IPC and never opens these files.

// Windows-only callers: the service commands and service mode.
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// Overrides the data folder (tests, portable use). Its permissions are left
/// alone: it is a developer setting.
pub const DATA_DIR_ENV: &str = "SLUICE_DATA_DIR";

/// Full control for SYSTEM and Administrators only, inherited by everything
/// inside, and not inheriting from the parent (`ProgramData` lets every user
/// read new files).
#[cfg(windows)]
const DACL_SDDL: &str = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

/// Where the data lives: the override, else the machine-wide app data folder.
pub fn data_dir() -> PathBuf {
    data_dir_from(std::env::var_os(DATA_DIR_ENV))
}

fn data_dir_from(override_dir: Option<OsString>) -> PathBuf {
    if let Some(dir) = override_dir.filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData")
            .filter(|d| !d.is_empty())
            .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
        base.join("Sluice")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/var/lib/sluice")
    }
}

/// Whether the data folder is the standard one, not an override.
pub fn is_default() -> bool {
    std::env::var_os(DATA_DIR_ENV).is_none_or(|d| d.is_empty())
}

/// The service's log file.
#[allow(dead_code)] // used by the service mode in Task 7
pub fn log_path() -> PathBuf {
    log_path_in(&data_dir())
}

fn log_path_in(dir: &Path) -> PathBuf {
    dir.join("logs").join("sluiced.log")
}

/// Create `dir` if needed and lock it down (Windows). Applies to files
/// already inside, so a database made by an older build is covered too.
pub fn secure(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(windows)]
    apply_sddl(dir, DACL_SDDL)?;
    Ok(())
}

/// Delete `dir` and everything in it. Fine if it is already gone.
pub fn purge(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Set `sddl`'s DACL on `dir` as a protected DACL. Windows pushes it down
/// to the children that inherit.
#[cfg(windows)]
fn apply_sddl(dir: &Path, sddl: &str) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    };

    /// A descriptor the system allocated, freed on drop.
    struct Descriptor(PSECURITY_DESCRIPTOR);
    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: allocated by the system with LocalAlloc, used by
            // nothing after this.
            unsafe { LocalFree(self.0) };
        }
    }

    let wide_sddl: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut raw: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `wide_sddl` is NUL-terminated and outlives the call; on
    // success `raw` receives a LocalAlloc'd descriptor that we own.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide_sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut raw,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let descriptor = Descriptor(raw);

    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = ptr::null_mut();
    // SAFETY: `descriptor` is valid; `dacl` points inside it, so it stays
    // valid while `descriptor` lives.
    let ok =
        unsafe { GetSecurityDescriptorDacl(descriptor.0, &mut present, &mut dacl, &mut defaulted) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if present == 0 || dacl.is_null() {
        return Err(io::Error::other("the descriptor has no DACL"));
    }

    let wide_dir: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide_dir` is NUL-terminated and outlives the call; `dacl` is
    // valid (see above). The function copies the ACL, so it does not keep
    // the pointer.
    let status = unsafe {
        SetNamedSecurityInfoW(
            wide_dir.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            dacl,
            ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn override_wins_over_default() {
        assert_eq!(
            data_dir_from(Some(OsString::from("somewhere"))),
            PathBuf::from("somewhere")
        );
    }

    #[test]
    fn empty_override_is_ignored() {
        assert_eq!(data_dir_from(Some(OsString::new())), data_dir_from(None));
    }

    #[test]
    fn log_lives_in_a_logs_folder() {
        let dir = PathBuf::from("data");
        assert_eq!(
            log_path_in(&dir),
            PathBuf::from("data").join("logs").join("sluiced.log")
        );
    }

    #[test]
    fn purge_removes_folder_and_files() {
        let dir = TempDir::new("purge");
        let target = dir.path().join("Sluice");
        std::fs::create_dir_all(target.join("logs")).unwrap();
        std::fs::write(target.join("history.db"), b"x").unwrap();
        std::fs::write(target.join("logs").join("sluiced.log"), b"y").unwrap();
        purge(&target).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn purge_missing_folder_is_ok() {
        let dir = TempDir::new("purge-missing");
        purge(&dir.path().join("nothing-here")).unwrap();
    }

    #[cfg(windows)]
    mod acl {
        use std::os::windows::ffi::OsStrExt;
        use std::path::Path;
        use std::ptr;

        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
            SDDL_REVISION_1, SE_FILE_OBJECT,
        };
        use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};

        use super::*;

        /// The DACL of `path` as an SDDL string.
        fn dacl_of(path: &Path) -> String {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
            // SAFETY: `wide` is NUL-terminated; on success `descriptor` is a
            // LocalAlloc'd descriptor we free below.
            let status = unsafe {
                GetNamedSecurityInfoW(
                    wide.as_ptr(),
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    &mut descriptor,
                )
            };
            assert_eq!(status, 0, "GetNamedSecurityInfoW");
            let mut text: *mut u16 = ptr::null_mut();
            // SAFETY: `descriptor` is valid; `text` receives a LocalAlloc'd
            // NUL-terminated string.
            let ok = unsafe {
                ConvertSecurityDescriptorToStringSecurityDescriptorW(
                    descriptor,
                    SDDL_REVISION_1,
                    DACL_SECURITY_INFORMATION,
                    &mut text,
                    ptr::null_mut(),
                )
            };
            assert_ne!(
                ok, 0,
                "ConvertSecurityDescriptorToStringSecurityDescriptorW"
            );
            // SAFETY: `text` is NUL-terminated, so the scan stops inside it.
            let sddl = unsafe {
                let mut len = 0;
                while *text.add(len) != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
            };
            // SAFETY: both were allocated by the system with LocalAlloc.
            unsafe {
                LocalFree(text.cast());
                LocalFree(descriptor);
            }
            sddl
        }

        #[test]
        fn the_locked_down_sddl_is_the_spec_one() {
            assert_eq!(DACL_SDDL, "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
        }

        /// Not the real SDDL: it adds the owner so the test can clean up
        /// after itself without administrator rights. It proves the
        /// mechanism: protected, and pushed down to files already inside.
        #[test]
        fn apply_protects_the_folder_and_reaches_existing_files() {
            let dir = TempDir::new("acl-apply");
            let file = dir.path().join("history.db");
            std::fs::write(&file, b"x").unwrap();
            apply_sddl(
                dir.path(),
                "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)",
            )
            .unwrap();
            let folder = dacl_of(dir.path());
            assert!(folder.starts_with("D:P"), "{folder}");
            let inner = dacl_of(&file);
            assert!(inner.contains(";;;OW)"), "{inner}");
            assert!(inner.contains(";;;SY)"), "{inner}");
        }

        #[test]
        fn secure_leaves_only_system_and_administrators() {
            if !sluice_ipc::transport::is_elevated().unwrap() {
                eprintln!("skipped: needs an elevated terminal");
                return;
            }
            let dir = TempDir::new("acl-secure");
            let data = dir.path().join("Sluice");
            secure(&data).unwrap();
            let sddl = dacl_of(&data);
            assert!(sddl.starts_with("D:P"), "{sddl}");
            assert!(sddl.contains(";;;SY)") && sddl.contains(";;;BA)"), "{sddl}");
            assert_eq!(sddl.matches("(A;").count(), 2, "{sddl}");
        }

        #[test]
        fn secure_locks_an_existing_database_and_it_still_opens() {
            if !sluice_ipc::transport::is_elevated().unwrap() {
                eprintln!("skipped: needs an elevated terminal");
                return;
            }
            let dir = TempDir::new("acl-db");
            let data = dir.path().join("Sluice");
            std::fs::create_dir_all(&data).unwrap();
            let db = data.join("history.db");
            drop(sluice_store::Store::open(&db).unwrap());
            secure(&data).unwrap();
            assert_eq!(dacl_of(&db).matches("(A;").count(), 2);
            drop(sluice_store::Store::open(&db).unwrap());
        }
    }
}
