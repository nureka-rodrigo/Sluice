//! PID → app resolution from `/proc/<pid>/exe`.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sluice_core::{AppId, AppInfo, AppResolver, Pid, Programs};

use crate::programs::{app_path, appimage_path, flatpak_path, is_kernel_thread, name_of};

/// Where packages put their `.desktop` files. Not the home folders: the
/// service would show a name that any program can choose.
const ENTRIES: [&str; 4] = [
    "/usr/share/applications",
    "/usr/local/share/applications",
    "/var/lib/flatpak/exports/share/applications",
    "/var/lib/snapd/desktop/applications",
];
/// Where the program of an entry without a folder is looked for.
const PATH: [&str; 5] = [
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/local/games",
    "/usr/games",
];
/// How long names are used before the files are read again.
const NAMES_FOR: Duration = Duration::from_secs(600);
/// The most read of any one file.
const MOST_BYTES: u64 = 256 * 1024;
/// The most processes remembered.
const MOST_KNOWN: usize = 16_384;

struct Known {
    /// What `/proc/<pid>/exe` linked to.
    exe: PathBuf,
    info: AppInfo,
}

#[derive(Default)]
struct Processes {
    names: Programs<String>,
    names_read: Option<Instant>,
    known: HashMap<Pid, Known>,
}

/// Resolves a PID by reading the `/proc/<pid>/exe` link. What it finds is
/// kept, so that a process still has its name after it has exited. Clones
/// share what they know.
#[derive(Clone, Default)]
pub struct ProcAppResolver {
    shared: Arc<Mutex<Processes>>,
}

impl ProcAppResolver {
    fn lock(&self) -> MutexGuard<'_, Processes> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Lets go of a process that has been quiet for a while.
    pub(crate) fn forget(&self, pid: Pid) {
        self.lock().known.remove(&pid);
    }
}

impl AppResolver for ProcAppResolver {
    fn resolve(&mut self, pid: Pid) -> AppInfo {
        if pid == 0 {
            return AppInfo::system();
        }
        self.lock().resolve(pid)
    }
}

impl Processes {
    fn resolve(&mut self, pid: Pid) -> AppInfo {
        let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
            // Exited, or a kernel thread, which has no file.
            if let Some(known) = self.known.get(&pid) {
                return known.info.clone();
            }
            let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
            return if stat.is_ok_and(|stat| is_kernel_thread(&stat)) {
                AppInfo::system()
            } else {
                AppInfo::unknown()
            };
        };
        self.refresh_names();
        if let Some(known) = self.known.get(&pid).filter(|known| known.exe == exe) {
            return known.info.clone();
        }
        let path = path_of(pid, &exe.to_string_lossy());
        let info = AppInfo {
            name: name_of(&self.names, &path),
            app: AppId(path),
        };
        if self.known.len() < MOST_KNOWN || self.known.contains_key(&pid) {
            let known = Known {
                exe,
                info: info.clone(),
            };
            self.known.insert(pid, known);
        }
        info
    }

    fn refresh_names(&mut self) {
        if self.names_read.is_some_and(|at| at.elapsed() < NAMES_FOR) {
            return;
        }
        self.names_read = Some(Instant::now());
        self.names = Programs::read(&ENTRIES, &PATH, |entry| Some(entry.name));
        for known in self.known.values_mut() {
            known.info.name = name_of(&self.names, &known.info.app.0);
        }
    }
}

fn path_of(pid: Pid, exe: &str) -> String {
    let special = if exe.starts_with("/app/") {
        read_some(&PathBuf::from(format!("/proc/{pid}/root/.flatpak-info")))
            .and_then(|info| flatpak_path(exe, &String::from_utf8_lossy(&info)))
    } else if exe.starts_with("/tmp/.mount_") {
        read_some(&PathBuf::from(format!("/proc/{pid}/environ")))
            .and_then(|environ| appimage_path(exe, &environ))
    } else {
        None
    };
    special.unwrap_or_else(|| app_path(exe))
}

/// The start of an ordinary file. Others can decide what is at some of these
/// paths, so nothing that could make the service wait is opened for reading.
fn read_some(path: &Path) -> Option<Vec<u8>> {
    let file: File = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MOST_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_own_process() {
        let mut r = ProcAppResolver::default();
        let info = r.resolve(std::process::id());
        let exe = std::env::current_exe().unwrap();
        assert_eq!(info.app.0, exe.to_string_lossy());
        assert_eq!(info.name, exe.file_name().unwrap().to_string_lossy());
    }

    #[test]
    fn pid_zero_and_kernel_threads_are_the_system() {
        let mut r = ProcAppResolver::default();
        assert_eq!(r.resolve(0), AppInfo::system());
        // No process has a number this high.
        assert_eq!(r.resolve(Pid::MAX), AppInfo::unknown());
    }

    #[test]
    fn a_process_keeps_its_name_after_it_exits() {
        let mut r = ProcAppResolver::default();
        let mut child = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let running = r.clone().resolve(child.id());
        assert!(running.app.0.starts_with('/'), "{running:?}");
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(r.resolve(child.id()), running);
        r.forget(child.id());
        assert_eq!(r.resolve(child.id()), AppInfo::unknown());
    }
}
