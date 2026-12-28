//! PID → app resolution from `/proc/<pid>/exe`.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sluice_core::{AppId, AppInfo, AppResolver, DesktopEntry, Pid};

use crate::programs::{app_path, appimage_path, flatpak_path, is_kernel_thread, Found, Names};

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
    names: Names,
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
            name: self.names.of(&path),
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
        self.names = read_names();
        for known in self.known.values_mut() {
            known.info.name = self.names.of(&known.info.app.0);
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

fn read_names() -> Names {
    let mut names = Names::default();
    for folder in ENTRIES {
        let files = match fs::read_dir(folder) {
            Ok(files) => files,
            Err(e) => {
                if e.kind() != ErrorKind::NotFound {
                    tracing::debug!(folder, error = %e, "could not read the names of apps");
                }
                continue;
            }
        };
        for file in files.flatten() {
            let path = file.path();
            if path.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            // Flatpak and others put links here, so these are followed.
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(entry) = DesktopEntry::parse(&text) else {
                continue;
            };
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let program = find(&entry.program);
            let program = program
                .as_ref()
                .and_then(|(path, script)| Some((path.to_str()?, *script)));
            let found = program.map(|(path, script)| Found { path, script });
            names.add(&stem, &entry, found);
        }
    }
    names
}

/// The file that `program` stands for, and whether it is a script.
fn find(program: &str) -> Option<(PathBuf, bool)> {
    let path = if program.starts_with('/') {
        PathBuf::from(program)
    } else {
        PATH.iter()
            .map(|folder| Path::new(folder).join(program))
            .find(|path| path.is_file())?
    };
    let path = fs::canonicalize(path).ok()?;
    let mut start = [0; 2];
    let script = File::open(&path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| &start == b"#!");
    Some((path, script))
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
