//! Where the service binary may live. A service runs as LocalSystem, so its
//! exe must sit where only administrators can write, or any local user could
//! swap it and run code as SYSTEM.

// Windows-only callers: the service commands and service mode.
#![cfg_attr(not(windows), allow(dead_code))]

use std::path::{Path, PathBuf};

/// The folders `install` accepts: Program Files, both. Not the Windows
/// folder: parts of it (Tracing, Temp, Tasks) are writable by ordinary users.
#[cfg(windows)]
pub fn install_roots() -> Vec<PathBuf> {
    roots_from(|name| std::env::var_os(name))
}

/// The roots, given a way to read environment variables.
fn roots_from(get: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(get)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// A Windows absolute path as case-folded components, or `None` if it is
/// not a plain drive path (relative, UNC, `\\?\`) or has a `.` or `..` in it.
/// Done on the text, not with `Path`, so it behaves the same on every OS and
/// never touches the file system (no links followed).
fn components(path: &Path) -> Option<Vec<String>> {
    let text = path.to_str()?.to_lowercase();
    let mut parts = text.split(['\\', '/']);
    let drive = parts.next()?;
    let mut chars = drive.chars();
    let letter = chars.next()?;
    if !(letter.is_ascii_lowercase() && chars.as_str() == ":") {
        return None;
    }
    let mut out = vec![drive.to_string()];
    for part in parts.filter(|p| !p.is_empty()) {
        if part == "." || part == ".." {
            return None;
        }
        out.push(part.to_string());
    }
    Some(out)
}

/// Whether `exe` is strictly inside one of `roots`. A root itself is not a
/// binary, and `C:\Program Files Evil` is not inside `C:\Program Files`.
pub fn is_safe_location(exe: &Path, roots: &[PathBuf]) -> bool {
    let Some(exe) = components(exe) else {
        return false;
    };
    roots
        .iter()
        .filter_map(|r| components(r))
        .any(|root| exe.len() > root.len() && exe.iter().zip(&root).all(|(a, b)| a == b))
}

/// What `sluiced setup` does about the exe before it installs the service.
#[derive(Debug, PartialEq, Eq)]
pub enum SetupPlan {
    /// The exe already sits where the service may run from.
    InPlace,
    /// Copy the exe to this path first.
    CopyTo(PathBuf),
}

/// Where the service's exe should live, given the running exe `exe`.
///
/// Without `dir`, an exe already under a root stays where it is, and any
/// other is copied to `<first root>\Sluice\sluiced.exe`. With `dir` (dev and
/// test only, the caller has chosen to skip the safe-location rule), the
/// destination is `dir\sluiced.exe`. Either way an exe that already is the
/// destination is not copied onto itself.
pub fn setup_destination(
    exe: &Path,
    roots: &[PathBuf],
    dir: Option<&Path>,
) -> Result<SetupPlan, String> {
    let destination = match dir {
        Some(dir) => dir.join("sluiced.exe"),
        None => {
            if is_safe_location(exe, roots) {
                return Ok(SetupPlan::InPlace);
            }
            let root = roots.first().ok_or(
                "the ProgramFiles folder is not set, so Sluice cannot choose where to install",
            )?;
            root.join("Sluice").join("sluiced.exe")
        }
    };
    match (components(exe), components(&destination)) {
        (Some(from), Some(to)) if from == to => Ok(SetupPlan::InPlace),
        _ => Ok(SetupPlan::CopyTo(destination)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Vec<PathBuf> {
        vec![
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Program Files (x86)"),
            PathBuf::from(r"C:\Windows"),
        ]
    }

    fn safe(exe: &str) -> bool {
        is_safe_location(Path::new(exe), &roots())
    }

    #[test]
    fn inside_a_root_is_safe() {
        assert!(safe(r"C:\Program Files\Sluice\sluiced.exe"));
        assert!(safe(r"C:\Program Files (x86)\Sluice\sluiced.exe"));
        assert!(safe(r"C:\Windows\System32\sluiced.exe"));
    }

    #[test]
    fn root_itself_is_not_a_binary() {
        assert!(!safe(r"C:\Program Files"));
        assert!(!safe(r"C:\Program Files\"));
    }

    #[test]
    fn lookalike_prefix_is_refused() {
        assert!(!safe(r"C:\Program Files Evil\sluiced.exe"));
        assert!(!safe(r"C:\Program Files (x86)x\sluiced.exe"));
    }

    #[test]
    fn parent_dir_escape_is_refused() {
        assert!(!safe(r"C:\Program Files\..\Users\x\sluiced.exe"));
        assert!(!safe(r"C:\Program Files\.\Sluice\sluiced.exe"));
    }

    #[test]
    fn case_is_ignored() {
        assert!(safe(r"c:\program files\sluice\sluiced.exe"));
        assert!(safe(r"C:\PROGRAM FILES\SLUICE\SLUICED.EXE"));
    }

    #[test]
    fn other_drive_is_refused() {
        assert!(!safe(r"D:\Program Files\sluiced.exe"));
    }

    #[test]
    fn relative_and_unc_paths_are_refused() {
        assert!(!safe(r"sluiced.exe"));
        assert!(!safe(r"Program Files\Sluice\sluiced.exe"));
        assert!(!safe(r"\\server\share\Program Files\sluiced.exe"));
        assert!(!safe(r"\\?\C:\Program Files\Sluice\sluiced.exe"));
    }

    #[test]
    fn forward_slashes_mean_the_same() {
        assert!(safe("C:/Program Files/Sluice/sluiced.exe"));
        assert!(!safe("C:/Program Files Evil/sluiced.exe"));
    }

    #[test]
    fn no_roots_means_nothing_is_safe() {
        assert!(!is_safe_location(
            Path::new(r"C:\Program Files\Sluice\sluiced.exe"),
            &[]
        ));
    }

    #[test]
    fn a_relative_root_never_matches() {
        assert!(!is_safe_location(
            Path::new(r"Sluice\sluiced.exe"),
            &[PathBuf::from("Sluice")]
        ));
    }

    #[test]
    fn windows_folder_is_not_an_install_root() {
        // Some folders under Windows (Tracing, Temp, Tasks) let ordinary
        // users write, so the Windows folder cannot be trusted as a whole.
        let env = |name: &str| match name {
            "ProgramFiles" => Some(std::ffi::OsString::from(r"C:\Program Files")),
            "ProgramFiles(x86)" => Some(std::ffi::OsString::from(r"C:\Program Files (x86)")),
            "SystemRoot" => Some(std::ffi::OsString::from(r"C:\Windows")),
            _ => None,
        };
        assert_eq!(
            roots_from(env),
            [
                PathBuf::from(r"C:\Program Files"),
                PathBuf::from(r"C:\Program Files (x86)")
            ]
        );
    }

    #[test]
    fn unset_or_empty_variables_give_no_root() {
        let env = |name: &str| (name == "ProgramFiles").then(std::ffi::OsString::new);
        assert!(roots_from(env).is_empty());
    }

    fn plan(exe: &str, dir: Option<&str>) -> Result<SetupPlan, String> {
        setup_destination(Path::new(exe), &roots(), dir.map(Path::new))
    }

    fn program_files_sluice() -> PathBuf {
        PathBuf::from(r"C:\Program Files")
            .join("Sluice")
            .join("sluiced.exe")
    }

    #[test]
    fn setup_in_program_files_stays_in_place() {
        for exe in [
            r"C:\Program Files\Sluice\sluiced.exe",
            r"C:\Program Files\Other App\sluiced.exe",
        ] {
            assert_eq!(plan(exe, None), Ok(SetupPlan::InPlace), "{exe}");
        }
    }

    #[test]
    fn setup_elsewhere_copies_to_program_files_sluice() {
        assert_eq!(
            plan(r"C:\Users\me\Downloads\sluiced.exe", None),
            Ok(SetupPlan::CopyTo(program_files_sluice()))
        );
    }

    #[test]
    fn setup_destination_ignores_case() {
        assert_eq!(
            plan(r"C:\PROGRAM FILES\sluice\SLUICED.EXE", None),
            Ok(SetupPlan::InPlace)
        );
    }

    #[test]
    fn a_program_files_lookalike_is_copied() {
        assert_eq!(
            plan(r"C:\Program Files Evil\sluiced.exe", None),
            Ok(SetupPlan::CopyTo(program_files_sluice()))
        );
    }

    #[test]
    fn setup_with_dir_copies_there() {
        assert_eq!(
            plan(r"C:\Temp\a\sluiced.exe", Some(r"C:\Temp\b")),
            Ok(SetupPlan::CopyTo(
                PathBuf::from(r"C:\Temp\b").join("sluiced.exe")
            ))
        );
    }

    #[test]
    fn setup_with_dir_already_there_stays_in_place() {
        assert_eq!(
            plan(r"C:\Temp\b\sluiced.exe", Some(r"C:\Temp\b")),
            Ok(SetupPlan::InPlace)
        );
        // The same file spelled with other letter case.
        assert_eq!(
            plan(r"c:\temp\B\SLUICED.EXE", Some(r"C:\Temp\b")),
            Ok(SetupPlan::InPlace)
        );
    }

    #[test]
    fn setup_without_program_files_is_an_error() {
        let err = setup_destination(Path::new(r"C:\Users\me\sluiced.exe"), &[], None);
        assert!(err.unwrap_err().contains("ProgramFiles"));
    }
}
