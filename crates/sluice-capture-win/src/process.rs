//! PID → app resolution.
//!
//! An app is identified by its normalised executable path. Lookups are cached
//! per PID together with the process creation time, so a reused PID is
//! detected and re-resolved, and a process that exits mid-second keeps the
//! name it had.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use sluice_core::lower_path;
use sluice_core::{AppId, AppInfo, AppResolver, Pid};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

/// The idle process (0) and the kernel "System" process (4).
const SYSTEM_PIDS: [Pid; 2] = [0, 4];
/// Room for the longest Win32 path (32,767 UTF-16 units).
const IMAGE_BUF_LEN: usize = 32 * 1024;
/// Cache entries not resolved for this long are dropped.
const ENTRY_TTL: Duration = Duration::from_secs(5 * 60);
/// The cache is checked for stale entries at most this often.
const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Lowercase, use `\` as the separator and strip a `\\?\` prefix, so every
/// spelling of one executable gives the same [`AppId`].
pub fn normalise_path(raw: &str) -> String {
    let path = raw.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    lower_path(path)
}

/// The file stem in its original case (`Steam` for `C:\...\Steam.exe`); the
/// whole input if the stem is empty.
pub fn display_name(raw: &str) -> String {
    match Path::new(raw).file_stem() {
        Some(stem) if !stem.is_empty() => stem.to_string_lossy().into_owned(),
        _ => raw.to_owned(),
    }
}

struct CacheEntry {
    /// Process creation time as a FILETIME; tells a reused PID apart.
    created: u64,
    info: AppInfo,
    /// When this PID was last confirmed alive with this creation time.
    last_resolved: Instant,
}

/// Resolves PIDs with `OpenProcess` + `QueryFullProcessImageNameW`.
pub struct WinAppResolver {
    cache: HashMap<Pid, CacheEntry>,
    last_sweep: Instant,
    /// Reused for every image-name query, so a cache miss does not allocate
    /// 64 KiB.
    buf: Vec<u16>,
}

impl Default for WinAppResolver {
    fn default() -> Self {
        Self {
            cache: HashMap::new(),
            last_sweep: Instant::now(),
            buf: vec![0; IMAGE_BUF_LEN],
        }
    }
}

impl AppResolver for WinAppResolver {
    fn resolve(&mut self, pid: Pid) -> AppInfo {
        self.resolve_at(pid, Instant::now())
    }
}

impl WinAppResolver {
    fn resolve_at(&mut self, pid: Pid, now: Instant) -> AppInfo {
        if SYSTEM_PIDS.contains(&pid) {
            return AppInfo::system();
        }
        self.sweep(now);

        // Open fails when the process has exited or denies access. A known
        // PID keeps its cached name (it exited this second); its entry is not
        // refreshed, so it still ages out.
        let Some(handle) = ProcessHandle::open(pid) else {
            return self.cached_or_unknown(pid);
        };
        let Some(created) = handle.creation_time() else {
            return self.cached_or_unknown(pid);
        };
        if let Some(entry) = self.cache.get_mut(&pid) {
            if entry.created == created {
                entry.last_resolved = now;
                return entry.info.clone();
            }
        }

        // New PID, or a reused one: the cached entry (if any) is stale.
        match handle.image_path(&mut self.buf) {
            Some(path) => {
                let info = AppInfo {
                    app: AppId(normalise_path(&path)),
                    name: display_name(&path),
                };
                self.cache.insert(
                    pid,
                    CacheEntry {
                        created,
                        info: info.clone(),
                        last_resolved: now,
                    },
                );
                info
            }
            None => {
                self.cache.remove(&pid);
                AppInfo::unknown()
            }
        }
    }

    fn cached_or_unknown(&self, pid: Pid) -> AppInfo {
        self.cache
            .get(&pid)
            .map_or_else(AppInfo::unknown, |entry| entry.info.clone())
    }

    /// Drop entries not resolved for [`ENTRY_TTL`], at most once per
    /// [`SWEEP_EVERY`].
    fn sweep(&mut self, now: Instant) {
        if now.saturating_duration_since(self.last_sweep) < SWEEP_EVERY {
            return;
        }
        self.last_sweep = now;
        self.cache
            .retain(|_, entry| now.saturating_duration_since(entry.last_resolved) < ENTRY_TTL);
    }
}

/// An open process handle, closed on drop.
struct ProcessHandle(HANDLE);

impl ProcessHandle {
    fn open(pid: Pid) -> Option<Self> {
        // SAFETY: OpenProcess takes no pointers; it returns null on failure,
        // and a non-null handle is owned by the returned guard.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }

    /// The creation time as a 64-bit FILETIME value.
    fn creation_time(&self) -> Option<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: `self.0` is a live handle opened with
        // PROCESS_QUERY_LIMITED_INFORMATION, which GetProcessTimes accepts;
        // the four out-pointers are to distinct locals that outlive the call.
        let ok =
            unsafe { GetProcessTimes(self.0, &mut created, &mut exited, &mut kernel, &mut user) };
        (ok != 0)
            .then(|| (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    /// The Win32 path of the executable, decoded lossily from UTF-16.
    fn image_path(&self, buf: &mut [u16]) -> Option<String> {
        let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `self.0` is a live handle opened with
        // PROCESS_QUERY_LIMITED_INFORMATION; `buf` is writable for `len` u16s
        // and `len` is a valid in/out pointer. On success `len` is the number
        // of characters written, excluding the terminating null.
        let ok = unsafe {
            QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len)
        };
        if ok == 0 {
            return None;
        }
        let written = buf.get(..len as usize)?;
        Some(String::from_utf16_lossy(written))
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful OpenProcess and is closed
        // exactly once, here.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises() {
        assert_eq!(
            normalise_path(r"C:\Program Files\Steam\Steam.EXE"),
            r"c:\program files\steam\steam.exe"
        );
        assert_eq!(normalise_path(r"\\?\C:/Games/X.exe"), r"c:\games\x.exe");
        // A rule on this path must still find the file.
        assert_eq!(normalise_path("C:\\\u{130}\\X.exe"), "c:\\\u{130}\\x.exe");
    }

    #[test]
    fn non_ascii_paths_survive() {
        let raw = r"C:\Users\Nimal Perera\AppData\Local\Diskörd\Diskörd.exe";
        assert_eq!(display_name(raw), "Diskörd");
        assert_eq!(
            normalise_path(raw),
            r"c:\users\nimal perera\appdata\local\diskörd\diskörd.exe"
        );
    }

    #[test]
    fn system_pids() {
        let mut r = WinAppResolver::default();
        assert_eq!(r.resolve(0), AppInfo::system());
        assert_eq!(r.resolve(4), AppInfo::system());
    }

    #[test]
    fn resolves_own_process() {
        let mut r = WinAppResolver::default();
        let info = r.resolve(std::process::id());
        assert!(info.app.0.ends_with(".exe"));
        assert_eq!(info.app.0, info.app.0.to_lowercase());
    }

    #[test]
    fn dead_pid_is_unknown() {
        let mut r = WinAppResolver::default();
        assert_eq!(r.resolve(0xFFFF_FFF0), AppInfo::unknown());
    }

    #[test]
    fn exited_known_pid_keeps_cached_name() {
        // `cmd` with piped stdin waits for input, so it is alive for the
        // first lookup.
        let mut child = std::process::Command::new("cmd")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let mut r = WinAppResolver::default();
        let first = r.resolve(pid);
        assert_ne!(first, AppInfo::unknown());
        assert!(first.app.0.ends_with(r"\cmd.exe"), "{first:?}");
        child.kill().unwrap();
        child.wait().unwrap();
        // Dropping `child` closes our handle to it. OpenProcess then usually
        // fails; if another process (an antivirus, say) still holds a handle,
        // it succeeds with the same creation time. Either way the cached
        // entry must answer.
        drop(child);
        assert_eq!(r.resolve(pid), first);
    }

    #[test]
    fn unopenable_pid_falls_back_to_cache() {
        let dead: Pid = 0xFFFF_FFF0;
        let mut r = WinAppResolver::default();
        let known = AppInfo {
            app: AppId(r"c:\games\x.exe".to_owned()),
            name: "X".to_owned(),
        };
        r.cache.insert(
            dead,
            CacheEntry {
                created: 1,
                info: known.clone(),
                last_resolved: Instant::now(),
            },
        );
        assert_eq!(r.resolve(dead), known);
    }

    #[test]
    fn reused_pid_is_resolved_again() {
        let pid = std::process::id();
        let mut r = WinAppResolver::default();
        let real = r.resolve(pid);
        // Pretend an earlier process with this PID had another creation time.
        let stale = AppInfo {
            app: AppId("c:\\old\\gone.exe".to_owned()),
            name: "gone".to_owned(),
        };
        r.cache.get_mut(&pid).unwrap().created = 0;
        r.cache.get_mut(&pid).unwrap().info = stale;
        assert_eq!(r.resolve(pid), real);
    }

    #[test]
    fn stale_entries_are_evicted_at_most_once_a_minute() {
        let pid = std::process::id();
        let mut r = WinAppResolver::default();
        let t0 = Instant::now();
        r.resolve_at(pid, t0);
        let secs = |s| t0 + Duration::from_secs(s);

        r.sweep(secs(4 * 60 + 30)); // sweeps; entry is 4m30s old: kept
        assert_eq!(r.cache.len(), 1);
        r.sweep(secs(5 * 60 + 10)); // stale, but swept 40 s ago: kept
        assert_eq!(r.cache.len(), 1);
        r.sweep(secs(5 * 60 + 31)); // sweeps again: evicted
        assert!(r.cache.is_empty());
    }
}
