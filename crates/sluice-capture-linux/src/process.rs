//! PID → app resolution from `/proc/<pid>/exe`.

use std::path::Path;

use sluice_core::{AppId, AppInfo, AppResolver, Pid};

/// Resolves a PID by reading the `/proc/<pid>/exe` link. Kernel threads and
/// processes that exited or deny access resolve to [`AppInfo::unknown`].
#[derive(Debug, Default)]
pub struct ProcAppResolver {
    _private: (),
}

impl AppResolver for ProcAppResolver {
    fn resolve(&mut self, pid: Pid) -> AppInfo {
        if pid == 0 {
            return AppInfo::system();
        }
        match std::fs::read_link(format!("/proc/{pid}/exe")) {
            Ok(exe) => {
                let path = exe.to_string_lossy().into_owned();
                let name = display_name(&exe).unwrap_or_else(|| path.clone());
                AppInfo {
                    app: AppId(path),
                    name,
                }
            }
            Err(_) => AppInfo::unknown(),
        }
    }
}

fn display_name(exe: &Path) -> Option<String> {
    exe.file_stem()
        .filter(|stem| !stem.is_empty())
        .map(|stem| stem.to_string_lossy().into_owned())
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
        assert_eq!(info.name, exe.file_stem().unwrap().to_string_lossy());
    }

    #[test]
    fn pid_zero_is_system() {
        let mut r = ProcAppResolver::default();
        assert_eq!(r.resolve(0), AppInfo::system());
    }
}
