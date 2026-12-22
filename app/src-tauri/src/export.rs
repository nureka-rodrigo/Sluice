//! Saving a CSV or JSON export to the user's Downloads folder.
//!
//! The webview cannot be relied on to save a file itself, and a file dialog
//! would need a plugin. The screen hands over a name and the text; this picks
//! a safe file name that does not overwrite anything and says where it went.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

/// Largest export accepted. A year of daily rows is a few kilobytes; this
/// only stops a runaway caller.
const MAX_BYTES: usize = 8 << 20;

/// Longest file name kept, in characters, extension included.
const MAX_NAME: usize = 80;

/// Only plain characters survive, and the name always ends in `.csv` or
/// `.json`, so a caller cannot reach another folder or write an executable.
fn clean_name(name: &str) -> (String, &'static str) {
    let (stem, extension) = match name.strip_suffix(".json") {
        Some(stem) => (stem, "json"),
        None => (name.strip_suffix(".csv").unwrap_or(name), "csv"),
    };
    let mut kept: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(MAX_NAME - 5)
        .collect();
    if kept.trim_matches('-').is_empty() {
        kept = "sluice-export".to_owned();
    }
    (kept, extension)
}

/// Write `text` to a new file named after `name` in `dir`, adding ` (2)`,
/// ` (3)`... before the extension rather than replacing a file that exists.
fn save_in(dir: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    if text.len() > MAX_BYTES {
        return Err("the export is too large".into());
    }
    let (stem, extension) = clean_name(name);
    for n in 1..=1000 {
        let file = if n == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({n}).{extension}")
        };
        let path = dir.join(file);
        // `create_new` fails if the file exists, so nothing is overwritten.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(text.as_bytes())
                    .map_err(|e| format!("could not write the file: {e}"))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("could not create the file: {e}")),
        }
    }
    Err("too many exports with that name".into())
}

/// Save `text` as a file in Downloads; returns the full path.
#[tauri::command]
pub fn save_export(app: AppHandle, name: String, text: String) -> Result<String, String> {
    let dir = app
        .path()
        .download_dir()
        .map_err(|_| "could not find the Downloads folder".to_owned())?;
    save_in(&dir, &name, &text).map(|p| p.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sluice-export-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn names_are_plain_and_end_in_csv_or_json() {
        let full = |name: &str| {
            let (stem, extension) = clean_name(name);
            format!("{stem}.{extension}")
        };
        assert_eq!(
            full("sluice-usage-7d-2026-12-18.csv"),
            "sluice-usage-7d-2026-12-18.csv"
        );
        assert_eq!(full("sluice-all-7d.json"), "sluice-all-7d.json");
        assert_eq!(full("..\\..\\evil.exe"), "------evil-exe.csv");
        assert_eq!(full("a/b:c*?.csv"), "a-b-c--.csv");
        assert_eq!(full(""), "sluice-export.csv");
        assert_eq!(full("..."), "sluice-export.csv");
        assert!(full(&"x".repeat(500)).chars().count() <= MAX_NAME);
        assert!(full(&format!("{}.json", "x".repeat(500))).chars().count() <= MAX_NAME);
    }

    #[test]
    fn a_new_file_is_written_where_asked() {
        let dir = scratch("new");
        let path = save_in(&dir, "usage.csv", "a,b\r\n").unwrap();
        assert_eq!(path, dir.join("usage.csv"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a,b\r\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        let dir = scratch("clash");
        let first = save_in(&dir, "usage.csv", "one").unwrap();
        let second = save_in(&dir, "usage.csv", "two").unwrap();
        let third = save_in(&dir, "usage.csv", "three").unwrap();
        assert_eq!(second, dir.join("usage (2).csv"));
        assert_eq!(third, dir.join("usage (3).csv"));
        assert_eq!(std::fs::read_to_string(first).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(second).unwrap(), "two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_runaway_export_is_refused() {
        let dir = scratch("big");
        let err = save_in(&dir, "x.csv", &"a".repeat(MAX_BYTES + 1)).unwrap_err();
        assert_eq!(err, "the export is too large");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
