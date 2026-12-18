//! Helpers shared by the daemon's tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A fresh, empty folder under the system temp folder, removed on drop.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "sluiced-test-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether this process is elevated. A test that needs administrator rights
/// returns early when it is not, except on CI (`SLUICE_TEST_SERVICE=1`), where
/// the runner must be elevated: there a skip would hide a test that never ran.
#[cfg(windows)]
pub fn elevated_or_skip() -> bool {
    let yes = sluice_ipc::transport::is_elevated().unwrap();
    if !yes {
        assert!(
            std::env::var_os("SLUICE_TEST_SERVICE").is_none_or(|v| v != "1"),
            "SLUICE_TEST_SERVICE=1 but this process is not elevated"
        );
        eprintln!("skipped: needs an elevated terminal");
    }
    yes
}
