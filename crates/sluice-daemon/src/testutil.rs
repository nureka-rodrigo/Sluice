//! Helpers shared by the daemon's tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use sluice_core::{AppId, Applied, Error, Limiter, LimiterCaps, Lockdown, Problems, Result};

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

#[derive(Default)]
pub struct State {
    pub applied: BTreeMap<AppId, Applied>,
    pub problems: Problems,
    pub fail: bool,
    /// Only cap changes fail, as when WMI is broken.
    pub fail_caps: bool,
    /// The next cap change takes the old cap away and then fails.
    pub drop_next_cap: bool,
    /// With `drop_next_cap`: WMI stays busy, so later cap changes fail too.
    pub stall: bool,
    /// How often the caps were read.
    pub cap_reads: u32,
    /// Apps with only half a block.
    pub partial: BTreeSet<AppId>,
    /// Reading the caps finds none, as when WMI does not answer.
    pub blind_caps: bool,
    pub lockdown: Lockdown,
}

/// A firewall in memory. The test keeps the other handle on its state.
#[derive(Clone, Default)]
pub struct Fake(Arc<Mutex<State>>);

impl Fake {
    pub fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// Change what is held for `app`, dropping it when nothing is left.
    fn change(&self, app: &AppId, change: impl FnOnce(&mut Applied)) -> Result<()> {
        let mut state = self.state();
        if state.fail {
            return Err(Error::Backend("no".into()));
        }
        let mut applied = state.applied.remove(app).unwrap_or_else(|| Applied {
            app: app.clone(),
            blocked: false,
            up_bps: None,
        });
        change(&mut applied);
        if applied.blocked || applied.up_bps.is_some() {
            state.applied.insert(app.clone(), applied);
        }
        Ok(())
    }

    pub fn applied_paths(&self) -> Vec<String> {
        self.state().applied.keys().map(|a| a.0.clone()).collect()
    }

    /// Put `path` in the OS behind the service's back.
    pub fn hold(&self, path: &str, blocked: bool, up_bps: Option<u64>) {
        let app = AppId(path.to_owned());
        let applied = Applied {
            app: app.clone(),
            blocked,
            up_bps,
        };
        self.state().applied.insert(app, applied);
    }
}

impl Limiter for Fake {
    fn capabilities(&self) -> LimiterCaps {
        LimiterCaps::default()
    }

    fn set_block(&mut self, app: &AppId, blocked: bool) -> Result<()> {
        self.change(app, |a| a.blocked = blocked)
    }

    fn set_cap(&mut self, app: &AppId, up_bps: Option<u64>) -> Result<()> {
        if self.state().fail_caps {
            return Err(Error::Backend("no".into()));
        }
        if std::mem::take(&mut self.state().drop_next_cap) {
            self.change(app, |a| a.up_bps = None)?;
            let stall = self.state().stall;
            self.state().fail_caps |= stall;
            return Err(Error::Backend("no".into()));
        }
        self.change(app, |a| a.up_bps = up_bps)
    }

    fn set_lockdown(&mut self, on: bool) -> Result<()> {
        let mut state = self.state();
        if state.fail {
            return Err(Error::Backend("no".into()));
        }
        state.lockdown = if on { Lockdown::On } else { Lockdown::Off };
        Ok(())
    }

    fn lockdown_state(&mut self) -> Result<Lockdown> {
        Ok(self.state().lockdown)
    }

    fn remove(&mut self, app: &AppId) -> Result<()> {
        let mut state = self.state();
        if state.fail {
            return Err(Error::Backend("no".into()));
        }
        state.applied.remove(app);
        state.partial.remove(app);
        Ok(())
    }

    fn applied(&mut self, caps: bool) -> Result<Vec<Applied>> {
        let mut state = self.state();
        state.cap_reads += u32::from(caps);
        let mut applied: Vec<Applied> = state.applied.values().cloned().collect();
        if !caps || state.blind_caps {
            applied.iter_mut().for_each(|a| a.up_bps = None);
        }
        Ok(applied)
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        let state = self.state();
        let owned: BTreeSet<&AppId> = state.applied.keys().chain(&state.partial).collect();
        Ok(owned.into_iter().cloned().collect())
    }

    fn problems(&mut self, caps: bool) -> Problems {
        let mut problems = self.state().problems.clone();
        if !caps {
            problems.cap = None;
        }
        problems
    }
}
