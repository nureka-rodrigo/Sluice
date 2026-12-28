//! The rules, behind the [`Limiter`] the service uses.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use sluice_core::{
    AppId, AppInfo, AppResolver, Applied, Error, Limiter, LimiterCaps, Lockdown, Pid, Problems,
    Result,
};
use sluice_ipc::LOCKDOWN_MARK;

use crate::kernel::{Kernel, Pins, Program, Rules};

/// The rules of the installed service.
const GROUP: &str = "Sluice";

/// How often the files of the blocked apps are looked for. An update puts a
/// new one at the same path, and an AppImage has another one at each start.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// What tells whether another file is at a path: device, number and time of
/// the last change.
type Stamp = (u64, u64, i64, i64);

struct State {
    pins: Pins,
    mark: Option<&'static Path>,
    resolver: Box<dyn AppResolver>,
    rules: Rules,
    /// Loaded with the first rule and gone with the last.
    kernel: Option<Kernel>,
    /// The app of each process that has been seen running.
    apps: HashMap<(Pid, Program), String>,
    /// The file at each blocked path.
    files: HashMap<String, Program>,
    stamps: HashMap<String, Option<Stamp>>,
    /// Why the last change failed.
    problem: Option<String>,
    /// A failed look is logged once.
    look_failed: bool,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Blocks apps with eBPF programs on the root cgroup. Rules stay in force
/// when it is dropped.
pub struct LinuxLimiter {
    state: Arc<Mutex<State>>,
}

impl LinuxLimiter {
    /// `resolver` tells which app a process is.
    pub fn new(resolver: Box<dyn AppResolver>) -> Self {
        Self::with_group(GROUP, resolver)
    }

    /// Keep rules in another group. Tests use this to stay away from real ones.
    pub fn with_group(group: &str, resolver: Box<dyn AppResolver>) -> Self {
        let pins = Pins::new(&folder_of(group));
        let rules = pins.read().unwrap_or_else(|e| {
            // From another version. The service puts its list back in full.
            tracing::warn!(error = %e, "could not read the limits in force, so they are lifted");
            if let Err(e) = pins.remove() {
                tracing::warn!(error = %e, "could not lift them");
            }
            Rules::default()
        });
        let state = Arc::new(Mutex::new(State {
            pins,
            mark: mark_of(group),
            resolver,
            rules,
            kernel: None,
            apps: HashMap::new(),
            files: HashMap::new(),
            stamps: HashMap::new(),
            problem: None,
            look_failed: false,
        }));
        let weak = Arc::downgrade(&state);
        let started = std::thread::Builder::new()
            .name("sluice-limits".to_owned())
            .spawn(move || look_for_files(&weak));
        if let Err(e) = started {
            tracing::warn!(error = %e, "updated apps may get around their block");
        }
        Self { state }
    }

    fn change(&self, change: impl FnOnce(&mut Rules)) -> Result<()> {
        let mut state = lock(&self.state);
        let mut rules = state.rules.clone();
        change(&mut rules);
        state.apply(rules)
    }
}

/// Lift a lockdown without the service. Blocks stay.
pub fn lift_lockdown(group: &str) -> Result<()> {
    let pins = Pins::new(&folder_of(group));
    pins.end_lockdown().or_else(|e| {
        tracing::warn!(error = %e, "lifting every limit instead");
        pins.remove()
    })?;
    if let Some(mark) = mark_of(group) {
        set_mark(mark, false);
    }
    Ok(())
}

/// Names in /sys/fs/bpf cannot have every character.
fn folder_of(group: &str) -> String {
    let words: Vec<&str> = group
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.join("-").to_lowercase()
}

fn mark_of(group: &str) -> Option<&'static Path> {
    (group == GROUP).then(|| Path::new(LOCKDOWN_MARK))
}

fn set_mark(mark: &Path, on: bool) {
    let done = if on {
        fs::write(mark, "")
    } else {
        fs::remove_file(mark)
    };
    match done {
        Err(e) if on || e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "the app may not show the lockdown while the service is stopped");
        }
        _ => {}
    }
}

fn look_for_files(state: &Weak<Mutex<State>>) {
    loop {
        std::thread::sleep(LOOK_EVERY);
        let Some(state) = state.upgrade() else {
            return;
        };
        let mut state = lock(&state);
        match state.look() {
            Ok(()) => state.look_failed = false,
            Err(e) if !state.look_failed => {
                tracing::warn!(error = %e, "updated apps may get around their block");
                state.look_failed = true;
            }
            Err(_) => {}
        }
    }
}

impl State {
    /// Puts `rules` in force, or leaves everything as it was.
    fn apply(&mut self, rules: Rules) -> Result<()> {
        let before = std::mem::replace(&mut self.rules, rules);
        let done = self.enforce();
        match &done {
            Ok(()) => {
                self.problem = None;
                if let Some(mark) = self.mark {
                    set_mark(mark, self.rules.lockdown);
                }
            }
            Err(e) => {
                self.problem = Some(format!("This PC does not let Sluice cut apps off ({e})."));
                self.rules = before;
                // The same steps, so what was changed goes back.
                if self.kernel.is_some() {
                    let _ = self.write();
                }
            }
        }
        done
    }

    fn enforce(&mut self) -> Result<()> {
        if self.rules.is_empty() {
            self.pins.remove()?;
            self.kernel = None;
            self.apps.clear();
            self.files.clear();
            self.stamps.clear();
            return Ok(());
        }
        if self.kernel.is_some() && self.pins.in_place() {
            return self.write();
        }
        self.kernel = Some(Kernel::load()?);
        let done = self.write().and_then(|()| match &mut self.kernel {
            Some(kernel) => kernel.install(&self.pins),
            None => Ok(()),
        });
        if done.is_err() {
            self.kernel = None;
        }
        done
    }

    fn write(&mut self) -> Result<()> {
        self.find_files()?;
        let files = self.blocked_files();
        let Some(kernel) = &mut self.kernel else {
            return Ok(());
        };
        kernel.write_files(files)?;
        kernel.write_apps(&self.rules.blocked)?;
        kernel.set_lockdown(self.rules.lockdown)
    }

    /// Catches up with programs that were started or replaced.
    fn look(&mut self) -> Result<()> {
        if self.rules.blocked.is_empty() || self.kernel.is_none() {
            return Ok(());
        }
        self.find_files()?;
        let files = self.blocked_files();
        match &mut self.kernel {
            Some(kernel) => kernel.write_files(files),
            None => Ok(()),
        }
    }

    /// What to block for the rules: the file at each path, and what the
    /// processes of these apps run, which can be another one.
    fn blocked_files(&self) -> HashSet<Program> {
        let running = self
            .apps
            .iter()
            .filter(|(_, app)| self.rules.blocked.contains(*app))
            .map(|((_, program), _)| *program);
        running.chain(self.files.values().copied()).collect()
    }

    fn find_files(&mut self) -> Result<()> {
        let Some(kernel) = &mut self.kernel else {
            return Ok(());
        };
        if self.rules.blocked.is_empty() {
            self.apps.clear();
            self.files.clear();
            self.stamps.clear();
            return Ok(());
        }
        let running = kernel.processes()?;
        self.apps.retain(|process, _| running.contains(process));
        for process in running {
            if self.apps.contains_key(&process) {
                continue;
            }
            let info = self.resolver.resolve(process.0);
            // One that has exited in between.
            if info != AppInfo::unknown() {
                self.apps.insert(process, info.app.0);
            }
        }
        let stamps: HashMap<String, Option<Stamp>> = self
            .rules
            .blocked
            .iter()
            .map(|path| (path.clone(), stamp(path)))
            .collect();
        if stamps != self.stamps {
            self.files = kernel.files_at(stamps.keys().map(String::as_str))?;
            self.stamps = stamps;
        }
        Ok(())
    }
}

fn stamp(path: &str) -> Option<Stamp> {
    let found = fs::metadata(path).ok()?;
    Some((found.dev(), found.ino(), found.ctime(), found.ctime_nsec()))
}

impl Limiter for LinuxLimiter {
    fn capabilities(&self) -> LimiterCaps {
        LimiterCaps {
            upload: false,
            download: false,
            block: true,
        }
    }

    fn set_block(&mut self, app: &AppId, blocked: bool) -> Result<()> {
        self.change(|rules| {
            if blocked {
                rules.blocked.insert(app.0.clone());
            } else {
                rules.blocked.remove(&app.0);
            }
        })
    }

    fn set_cap(&mut self, _app: &AppId, up_bps: Option<u64>) -> Result<()> {
        match up_bps {
            Some(_) => Err(Error::Unsupported("upload caps on Linux")),
            None => Ok(()),
        }
    }

    fn set_lockdown(&mut self, on: bool) -> Result<()> {
        self.change(|rules| rules.lockdown = on)
    }

    fn lockdown_state(&mut self) -> Result<Lockdown> {
        let mut state = lock(&self.state);
        if !state.pins.in_place() {
            return Ok(Lockdown::Off);
        }
        // It can have been lifted without the service.
        let on = match &mut state.kernel {
            Some(kernel) => kernel.is_locked_down()?,
            None => state.rules.lockdown,
        };
        Ok(if on { Lockdown::On } else { Lockdown::Off })
    }

    fn remove(&mut self, app: &AppId) -> Result<()> {
        self.set_block(app, false)
    }

    fn applied(&mut self, _caps: bool) -> Result<Vec<Applied>> {
        let state = lock(&self.state);
        if !state.pins.in_place() {
            return Ok(Vec::new());
        }
        Ok(state
            .rules
            .blocked
            .iter()
            .map(|path| Applied {
                app: AppId(path.clone()),
                blocked: true,
                up_bps: None,
            })
            .collect())
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        let state = lock(&self.state);
        Ok(state.rules.blocked.iter().cloned().map(AppId).collect())
    }

    fn problems(&mut self, _caps: bool) -> Problems {
        Problems {
            block: lock(&self.state).problem.clone(),
            cap: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_has_a_folder_of_its_own() {
        assert_eq!(folder_of("Sluice"), "sluice");
        assert_eq!(folder_of("Sluice (dev)"), "sluice-dev");
        assert!(mark_of("Sluice").is_some());
        assert!(mark_of("Sluice (dev)").is_none());
    }
}
