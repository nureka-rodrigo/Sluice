//! A log file with a size cap. A service has no console, so `sluiced` logs
//! to a file in the data folder. At the cap the file is renamed to
//! `<name>.1` (replacing the old one) and a new one starts, so the logs
//! never take more than about twice the cap.
//!
//! Logging must never stop the daemon: a file that cannot be opened or
//! written (full disk, no rights) turns the writer into a sink that discards
//! lines and tries to open the file again on the next write.

// Windows-only callers: the service commands and service mode.
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;

/// The cap for `sluiced.log`.
pub const LOG_CAP: u64 = 5 * 1024 * 1024;

pub struct RotatingFile {
    path: PathBuf,
    cap: u64,
    file: Option<File>,
    /// Bytes in the current file, counted in memory after one read at open.
    size: u64,
}

impl RotatingFile {
    /// Open `path` for appending, creating its folder if needed. Never
    /// fails: see the module notes.
    pub fn open(path: PathBuf, cap: u64) -> Self {
        let mut log = Self {
            path,
            cap,
            file: None,
            size: 0,
        };
        log.reopen();
        log
    }

    fn reopen(&mut self) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.size = self
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
    }

    fn rotated_path(&self) -> PathBuf {
        let mut name = OsString::from(self.path.file_name().unwrap_or_default());
        name.push(".1");
        self.path.with_file_name(name)
    }

    fn rotate(&mut self) {
        self.file = None;
        let old = self.rotated_path();
        // Windows will not rename over an existing file.
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&self.path, &old);
        self.reopen();
    }
}

impl Write for RotatingFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.file.is_none() {
            self.reopen();
        }
        if self.file.is_some() && self.size > 0 && self.size + buf.len() as u64 > self.cap {
            self.rotate();
        }
        if let Some(file) = self.file.as_mut() {
            match file.write_all(buf) {
                Ok(()) => self.size += buf.len() as u64,
                // Drop the handle; the next write opens it afresh.
                Err(_) => self.file = None,
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = self.file.as_mut() {
            let _ = file.flush();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::testutil::TempDir;

    fn read(path: &std::path::Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn appends_lines() {
        let dir = TempDir::new("log-append");
        let path = dir.path().join("sluiced.log");
        let mut log = RotatingFile::open(path.clone(), 1000);
        log.write_all(b"one\n").unwrap();
        log.write_all(b"two\n").unwrap();
        drop(log);
        // A second run adds to the same file.
        let mut log = RotatingFile::open(path.clone(), 1000);
        log.write_all(b"three\n").unwrap();
        drop(log);
        assert_eq!(read(&path), "one\ntwo\nthree\n");
    }

    #[test]
    fn creates_the_missing_folder() {
        let dir = TempDir::new("log-mkdir");
        let path = dir.path().join("logs").join("sluiced.log");
        let mut log = RotatingFile::open(path.clone(), 1000);
        log.write_all(b"hello\n").unwrap();
        drop(log);
        assert_eq!(read(&path), "hello\n");
    }

    #[test]
    fn rotates_at_the_cap() {
        let dir = TempDir::new("log-rotate");
        let path = dir.path().join("sluiced.log");
        let old = dir.path().join("sluiced.log.1");
        let mut log = RotatingFile::open(path.clone(), 100);
        for line in ["a", "b", "c"] {
            log.write_all(format!("{}\n", line.repeat(49)).as_bytes())
                .unwrap();
        }
        drop(log);
        assert_eq!(std::fs::metadata(&old).unwrap().len(), 100);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 50);
        assert!(read(&path).starts_with('c'));
    }

    #[test]
    fn old_file_is_replaced_not_stacked() {
        let dir = TempDir::new("log-replace");
        let path = dir.path().join("sluiced.log");
        let mut log = RotatingFile::open(path.clone(), 10);
        for line in ["11111111", "22222222", "33333333"] {
            log.write_all(line.as_bytes()).unwrap();
        }
        drop(log);
        assert_eq!(read(&path), "33333333");
        assert_eq!(read(&dir.path().join("sluiced.log.1")), "22222222");
        assert!(!dir.path().join("sluiced.log.2").exists());
    }

    #[test]
    fn reopens_and_keeps_counting() {
        let dir = TempDir::new("log-reopen");
        let path = dir.path().join("sluiced.log");
        std::fs::write(&path, [b'x'; 90]).unwrap();
        let mut log = RotatingFile::open(path.clone(), 100);
        log.write_all(&[b'y'; 20]).unwrap();
        drop(log);
        assert_eq!(
            std::fs::metadata(dir.path().join("sluiced.log.1"))
                .unwrap()
                .len(),
            90
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 20);
    }

    #[test]
    fn unwritable_target_never_errors() {
        let dir = TempDir::new("log-unwritable");
        // A folder where the file should be: it can never be opened.
        let path = dir.path().join("sluiced.log");
        std::fs::create_dir(&path).unwrap();
        let mut log = RotatingFile::open(path, 100);
        assert_eq!(log.write(b"lost\n").unwrap(), 5);
        log.flush().unwrap();
    }
}
