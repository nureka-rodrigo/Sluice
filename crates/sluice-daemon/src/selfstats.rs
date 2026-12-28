//! The daemon's own memory and CPU use, reported in each snapshot.

use std::time::{Duration, Instant};

use sluice_ipc::DaemonStats;

/// CPU use as a percentage of the whole machine: `cpu_delta` of process time
/// over `wall_delta` of wall time across `cpus` logical processors. Always
/// finite and within 0.0..=100.0; 0.0 when `wall_delta` or `cpus` is zero.
pub fn cpu_pct(cpu_delta: Duration, wall_delta: Duration, cpus: u32) -> f32 {
    let capacity = wall_delta.as_secs_f64() * f64::from(cpus);
    if capacity <= 0.0 {
        return 0.0;
    }
    // Clamp in f64, where every Duration is finite, before narrowing.
    (100.0 * cpu_delta.as_secs_f64() / capacity).clamp(0.0, 100.0) as f32
}

/// Samples the daemon's memory and CPU use once per tick.
pub struct SelfStats {
    last: Option<(Duration, Instant)>,
    cpus: u32,
}

impl SelfStats {
    pub fn new() -> Self {
        let cpus = std::thread::available_parallelism()
            .map_or(1, |n| u32::try_from(n.get()).unwrap_or(u32::MAX));
        Self { last: None, cpus }
    }

    /// Reads the process's working set and CPU time. The first call reports
    /// 0.0 CPU (no earlier sample to compare with); when the OS cannot be
    /// read the result is `DaemonStats::default()`.
    pub fn sample(&mut self, now: Instant) -> DaemonStats {
        let Some((mem_bytes, cpu_time)) = read_process() else {
            return DaemonStats::default();
        };
        let pct = self.last.map_or(0.0, |(prev_cpu, prev_at)| {
            cpu_pct(
                cpu_time.saturating_sub(prev_cpu),
                now.saturating_duration_since(prev_at),
                self.cpus,
            )
        });
        self.last = Some((cpu_time, now));
        DaemonStats {
            mem_bytes,
            cpu_pct: pct,
        }
    }
}

/// `(working set bytes, kernel + user CPU time)` of this process.
#[cfg(windows)]
fn read_process() -> Option<(u64, Duration)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    // SAFETY: `GetCurrentProcess` returns a pseudo handle that is always
    // valid for this process and needs no `CloseHandle`.
    let process = unsafe { GetCurrentProcess() };

    // SAFETY: PROCESS_MEMORY_COUNTERS is plain integers, so all-zero is valid.
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: `counters` is writable and `cb` is its size; the call only
    // writes within it.
    if unsafe { GetProcessMemoryInfo(process, &mut counters, counters.cb) } == 0 {
        return None;
    }

    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: all four out pointers are valid, writable FILETIMEs.
    if unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return None;
    }
    // FILETIME durations are in 100 ns ticks, split into two u32 halves.
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    let total = ticks(kernel).saturating_add(ticks(user));
    Some((
        counters.WorkingSetSize as u64,
        Duration::from_nanos(total.saturating_mul(100)),
    ))
}

/// `(resident bytes, kernel + user CPU time)` of this process.
#[cfg(unix)]
fn read_process() -> Option<(u64, Duration)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    // SAFETY: the structure is plain numbers, so all-zero is valid.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is valid and writable.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }
    let time = |t: libc::timeval| {
        Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64)
    };
    Some((
        resident_bytes(&status)?,
        time(usage.ru_utime) + time(usage.ru_stime),
    ))
}

/// From the line `VmRSS:     5120 kB` of `/proc/<pid>/status`.
#[cfg(unix)]
fn resident_bytes(status: &str) -> Option<u64> {
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kib.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    #[cfg(unix)]
    #[test]
    fn resident_memory_is_read_in_bytes() {
        let status = "Name:\tsluiced\nVmRSS:\t    5120 kB\nThreads:\t4\n";
        assert_eq!(resident_bytes(status), Some(5120 * 1024));
        assert_eq!(resident_bytes("Name:\ta\n"), None);
    }

    #[test]
    fn cpu_pct_is_share_of_all_cpus() {
        assert_eq!(cpu_pct(SEC, SEC, 1), 100.0);
        assert_eq!(cpu_pct(Duration::from_millis(500), SEC, 4), 12.5);
    }

    #[test]
    fn cpu_pct_is_zero_without_work_or_window() {
        assert_eq!(cpu_pct(Duration::ZERO, SEC, 8), 0.0);
        assert_eq!(cpu_pct(SEC, Duration::ZERO, 8), 0.0);
        assert_eq!(cpu_pct(SEC, SEC, 0), 0.0);
    }

    #[test]
    fn cpu_pct_is_clamped() {
        assert_eq!(cpu_pct(Duration::from_secs(3), SEC, 2), 100.0);
    }

    #[test]
    fn cpu_pct_stays_finite_for_extreme_input() {
        let pct = cpu_pct(Duration::MAX, Duration::from_nanos(1), 1);
        assert!(pct.is_finite());
        assert_eq!(pct, 100.0);
    }

    #[cfg(windows)]
    #[test]
    fn read_process_reports_this_process() {
        let (mem, before) = read_process().expect("process info");
        assert!(mem > 1_000_000, "working set {mem}");
        // Burn CPU until the (coarse) process clock advances.
        let start = Instant::now();
        let mut x = 0u64;
        let mut after = before;
        while after <= before && start.elapsed() < Duration::from_secs(5) {
            for i in 0..1_000_000u64 {
                x = x.wrapping_add(std::hint::black_box(i));
            }
            after = read_process().expect("process info").1;
        }
        std::hint::black_box(x);
        assert!(after > before, "cpu time did not advance");
        assert!(after > Duration::ZERO);
    }

    #[test]
    fn first_sample_has_zero_cpu() {
        assert_eq!(SelfStats::new().sample(Instant::now()).cpu_pct, 0.0);
    }
}
