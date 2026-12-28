//! The data folder: the history database and the logs. It belongs to the
//! daemon, so it is locked to SYSTEM and Administrators, or to root. The GUI
//! reads history through IPC and never opens these files.

// Windows-only callers: the service commands and the log file.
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

/// [`DACL_SDDL`] plus Administrators as the owner, for creating the folder.
#[cfg(windows)]
const OWNED_SDDL: &str = "O:BAD:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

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
pub fn log_path() -> PathBuf {
    log_path_in(&data_dir())
}

fn log_path_in(dir: &Path) -> PathBuf {
    dir.join("logs").join("sluiced.log")
}

/// Create `dir` if needed and lock it down, so only root can use it, or
/// SYSTEM and Administrators.
///
/// On Windows, `ProgramData` lets any user create folders, so a user could make
/// `Sluice` first and keep owning it, then read the history or steer what
/// the SYSTEM service writes there. So an existing folder is trusted only if
/// it is a real folder owned by SYSTEM or Administrators; anything else is
/// moved aside and a fresh folder is created, with its protected DACL and
/// owner set in the same call that creates it (no window in between). A
/// trusted folder gets the DACL applied again, which also covers a database
/// made by an older build.
pub fn secure(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match classify(dir)? {
            Existing::Missing => create_locked(dir),
            Existing::Trusted => apply_sddl(dir, DACL_SDDL),
            Existing::Untrusted => {
                let aside = move_aside(dir)?;
                tracing::warn!(
                    from = %dir.display(),
                    to = %aside.display(),
                    "the data folder was not ours; moved it aside and made a new one"
                );
                create_locked(dir)
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            other => return other,
        }
        // Only root can put anything in /var/lib, so nothing is moved aside
        // here. Something odd is left alone, and not used.
        let there = std::fs::symlink_metadata(dir)?;
        // SAFETY: no arguments, and it cannot fail.
        if !there.is_dir() || there.uid() != unsafe { libc::geteuid() } {
            return Err(io::Error::other("it is not a folder of this user"));
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
}

/// Make `dir` ready to use: locked down when it is the standard folder
/// (`locked`), as it is when it is an override. Creates it first, so nothing
/// else (a log file, the database) can make it with open permissions.
pub fn prepare(dir: &Path, locked: bool) -> io::Result<()> {
    if locked {
        secure(dir)
    } else {
        std::fs::create_dir_all(dir)
    }
}

/// Delete `dir` and everything in it. Fine if it is already gone.
pub fn purge(dir: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// What is at the data folder's path.
#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
enum Existing {
    Missing,
    /// A real folder owned by SYSTEM or Administrators.
    Trusted,
    /// A file, a link or junction, or a folder someone else owns.
    Untrusted,
}

#[cfg(windows)]
fn classify(path: &Path) -> io::Result<Existing> {
    use std::os::windows::fs::MetadataExt;

    /// `FILE_ATTRIBUTE_REPARSE_POINT`: a symbolic link or a junction.
    const REPARSE_POINT: u32 = 0x400;

    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Existing::Missing),
        Err(e) => return Err(e),
    };
    if meta.file_attributes() & REPARSE_POINT != 0 || !meta.is_dir() {
        return Ok(Existing::Untrusted);
    }
    Ok(if is_trusted_owner_sid(&owner_sid(path)?) {
        Existing::Trusted
    } else {
        Existing::Untrusted
    })
}

/// SYSTEM and the Administrators group.
#[cfg(windows)]
fn is_trusted_owner_sid(sid: &str) -> bool {
    matches!(sid, "S-1-5-18" | "S-1-5-32-544")
}

/// Rename `dir` to `<name>.untrusted-<unix seconds>` next to it. Nothing is
/// deleted: what is inside is not ours to remove.
#[cfg(windows)]
fn move_aside(dir: &Path) -> io::Result<PathBuf> {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut name = dir.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".untrusted-{secs}"));
    let target = dir.with_file_name(name);
    std::fs::rename(dir, &target)?;
    Ok(target)
}

/// A system-allocated block (descriptor or string), freed on drop.
#[cfg(windows)]
struct Local(*mut core::ffi::c_void);

#[cfg(windows)]
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: allocated by the system with LocalAlloc, used by nothing
        // after this.
        unsafe { windows_sys::Win32::Foundation::LocalFree(self.0) };
    }
}

#[cfg(windows)]
fn wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// A security descriptor made from `sddl`.
#[cfg(windows)]
fn descriptor_from_sddl(sddl: &str) -> io::Result<Local> {
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };

    let wide_sddl: Vec<u16> = sddl.encode_utf16().chain([0]).collect();
    let mut raw = std::ptr::null_mut();
    // SAFETY: `wide_sddl` is NUL-terminated and outlives the call; on
    // success `raw` receives a LocalAlloc'd descriptor that we own.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide_sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut raw,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Local(raw))
}

/// The owner of `path` as a SID string such as `S-1-5-18`.
#[cfg(windows)]
fn owner_sid(path: &Path) -> io::Result<String> {
    use std::ptr;

    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::OWNER_SECURITY_INFORMATION;

    let wide_path = wide(path);
    let mut owner = ptr::null_mut();
    let mut descriptor = ptr::null_mut();
    // SAFETY: `wide_path` is NUL-terminated and outlives the call; on
    // success `owner` points inside `descriptor`, a LocalAlloc'd block we
    // own and keep alive below.
    let status = unsafe {
        GetNamedSecurityInfoW(
            wide_path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let _descriptor = Local(descriptor);
    let mut text: *mut u16 = ptr::null_mut();
    // SAFETY: `owner` is a valid SID (see above); on success `text` receives
    // a LocalAlloc'd NUL-terminated string.
    if unsafe { ConvertSidToStringSidW(owner, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _text = Local(text.cast());
    // SAFETY: `text` is NUL-terminated, so the scan stops inside the string.
    Ok(unsafe {
        let mut len = 0;
        while *text.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
    })
}

/// Create the folder with its owner and protected DACL set by the creating
/// call itself. Fails with `AlreadyExists` if it is there. Owning it as
/// Administrators needs an elevated or SYSTEM caller; anyone else gets the
/// default owner.
#[cfg(windows)]
fn create_locked(dir: &Path) -> io::Result<()> {
    /// `ERROR_INVALID_OWNER`.
    const INVALID_OWNER: i32 = 1307;
    match create_with_sddl(dir, OWNED_SDDL) {
        Err(e) if e.raw_os_error() == Some(INVALID_OWNER) => create_with_sddl(dir, DACL_SDDL),
        other => other,
    }
}

#[cfg(windows)]
fn create_with_sddl(dir: &Path, sddl: &str) -> io::Result<()> {
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;

    let descriptor = descriptor_from_sddl(sddl)?;
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    let wide_dir = wide(dir);
    // SAFETY: `wide_dir` is NUL-terminated; `attrs` and the descriptor it
    // points to (owned by `descriptor`) outlive the call.
    if unsafe { CreateDirectoryW(wide_dir.as_ptr(), &attrs) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Set `sddl`'s DACL on `dir` as a protected DACL. Windows pushes it down
/// to the children that inherit.
#[cfg(windows)]
fn apply_sddl(dir: &Path, sddl: &str) -> io::Result<()> {
    use std::ptr;

    use windows_sys::Win32::Security::Authorization::{SetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, ACL, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION,
    };

    let descriptor = descriptor_from_sddl(sddl)?;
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

    let wide_dir = wide(dir);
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
    fn prepare_makes_an_overridden_folder_as_it_is() {
        let dir = TempDir::new("prepare");
        let nested = dir.path().join("a").join("b");
        prepare(&nested, false).unwrap();
        assert!(nested.is_dir());
        // Doing it again is fine.
        prepare(&nested, false).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn secure_leaves_only_the_owner() {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let dir = TempDir::new("secure");
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        let fresh = dir.path().join("a").join("sluice");
        secure(&fresh).unwrap();
        assert_eq!(mode(&fresh), 0o700);

        let open = dir.path().join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        secure(&open).unwrap();
        assert_eq!(mode(&open), 0o700);

        let link = dir.path().join("link");
        symlink(&open, &link).unwrap();
        secure(&link).unwrap_err();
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
        fn only_system_and_administrators_own_a_trusted_folder() {
            assert!(is_trusted_owner_sid("S-1-5-18"));
            assert!(is_trusted_owner_sid("S-1-5-32-544"));
            // Users, Authenticated Users, a person.
            assert!(!is_trusted_owner_sid("S-1-5-32-545"));
            assert!(!is_trusted_owner_sid("S-1-5-11"));
            assert!(!is_trusted_owner_sid("S-1-5-21-1-2-3-1001"));
        }

        #[test]
        fn the_owner_of_a_folder_is_read_as_a_sid() {
            let dir = TempDir::new("acl-owner");
            let sid = owner_sid(dir.path()).unwrap();
            assert!(sid.starts_with("S-1-"), "{sid}");
        }

        #[test]
        fn a_missing_path_is_missing() {
            let dir = TempDir::new("acl-missing");
            assert_eq!(
                classify(&dir.path().join("nothing")).unwrap(),
                Existing::Missing
            );
        }

        #[test]
        fn the_windows_folder_is_not_trusted() {
            // Owned by TrustedInstaller, which is not SYSTEM or Administrators.
            let root = std::env::var("SystemRoot").unwrap();
            assert_eq!(classify(Path::new(&root)).unwrap(), Existing::Untrusted);
        }

        #[test]
        fn a_file_is_never_trusted() {
            let dir = TempDir::new("acl-file");
            let file = dir.path().join("Sluice");
            std::fs::write(&file, b"x").unwrap();
            assert_eq!(classify(&file).unwrap(), Existing::Untrusted);
        }

        #[test]
        fn a_junction_is_never_trusted() {
            let dir = TempDir::new("acl-junction");
            let target = dir.path().join("target");
            std::fs::create_dir(&target).unwrap();
            let link = dir.path().join("Sluice");
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&target)
                .output()
                .unwrap();
            assert!(made.status.success(), "mklink failed");
            assert_eq!(classify(&link).unwrap(), Existing::Untrusted);
            // Remove the link itself, never what it points at.
            std::fs::remove_dir(&link).unwrap();
        }

        /// Not the real SDDL: it adds the owner rights so the test can clean up.
        #[test]
        fn create_locked_makes_a_new_folder_and_refuses_an_existing_one() {
            let dir = TempDir::new("acl-create");
            let new = dir.path().join("Sluice");
            let sddl = "D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)";
            create_with_sddl(&new, sddl).unwrap();
            assert!(new.is_dir());
            assert!(dacl_of(&new).starts_with("D:P"), "{}", dacl_of(&new));
            let again = create_with_sddl(&new, sddl).unwrap_err();
            assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
        }

        #[test]
        fn move_aside_keeps_the_folder_under_another_name() {
            let dir = TempDir::new("acl-aside");
            let squat = dir.path().join("Sluice");
            std::fs::create_dir(&squat).unwrap();
            std::fs::write(squat.join("planted.txt"), b"x").unwrap();
            let moved = move_aside(&squat).unwrap();
            assert!(!squat.exists());
            assert!(moved
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("Sluice.untrusted-"));
            assert!(moved.join("planted.txt").exists());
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
            if !crate::testutil::elevated_or_skip() {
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
            if !crate::testutil::elevated_or_skip() {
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
