//! Highest download and upload rates seen since local midnight.

use sluice_ipc::{Peak, PeakToday};

/// Opaque local calendar day: `y*10000 + m*100 + d` on Windows (local time),
/// days since the Unix epoch (UTC) elsewhere.
pub type Day = u32;

/// The current local day. On Windows this reads the local clock and ignores
/// `unix_ms`; elsewhere it derives the day from `unix_ms`.
#[cfg(windows)]
pub fn today(_unix_ms: u64) -> Day {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    let mut now = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    // SAFETY: `now` is a valid, writable SYSTEMTIME; GetLocalTime only
    // writes to it and cannot fail.
    unsafe { GetLocalTime(&mut now) };
    u32::from(now.wYear) * 10_000 + u32::from(now.wMonth) * 100 + u32::from(now.wDay)
}

#[cfg(not(windows))]
pub fn today(unix_ms: u64) -> Day {
    // Saturate rather than wrap: a day count past u32::MAX is ~11 million years out.
    u32::try_from(unix_ms / 86_400_000).unwrap_or(u32::MAX)
}

/// Tracks each direction's peak rate for the current day.
#[derive(Default)]
pub struct PeakTracker {
    day: Option<Day>,
    peak: PeakToday,
}

impl PeakTracker {
    /// Folds one tick into the peaks and returns them. A new `day` clears the
    /// peaks first. Each direction keeps its own maximum: a strictly higher
    /// rate replaces the peak and its time, an equal rate keeps the earlier
    /// time, and a zero rate never sets a peak.
    pub fn update(&mut self, day: Day, down_bps: u64, up_bps: u64, unix_ms: u64) -> PeakToday {
        if self.day != Some(day) {
            self.day = Some(day);
            self.peak = PeakToday::default();
        }
        raise(&mut self.peak.down, down_bps, unix_ms);
        raise(&mut self.peak.up, up_bps, unix_ms);
        self.peak
    }
}

fn raise(peak: &mut Peak, bps: u64, unix_ms: u64) {
    if bps > peak.bps {
        *peak = Peak { bps, unix_ms };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(bps: u64, unix_ms: u64) -> Peak {
        Peak { bps, unix_ms }
    }

    fn seeded() -> PeakTracker {
        let mut t = PeakTracker::default();
        t.update(1, 100, 50, 10);
        t
    }

    #[test]
    fn first_traffic_sets_peak() {
        let mut t = PeakTracker::default();
        let p = t.update(1, 100, 50, 10);
        assert_eq!(p.down, peak(100, 10));
        assert_eq!(p.up, peak(50, 10));
    }

    #[test]
    fn lower_rate_keeps_peak() {
        let mut t = seeded();
        let p = t.update(1, 90, 40, 20);
        assert_eq!(p.down, peak(100, 10));
        assert_eq!(p.up, peak(50, 10));
    }

    #[test]
    fn higher_rate_replaces_and_directions_are_independent() {
        let mut t = seeded();
        t.update(1, 90, 40, 20);
        let p = t.update(1, 200, 10, 30);
        assert_eq!(p.down, peak(200, 30));
        assert_eq!(p.up, peak(50, 10));
    }

    #[test]
    fn equal_rate_keeps_earlier_time() {
        let mut t = seeded();
        t.update(1, 200, 10, 30);
        let p = t.update(1, 200, 50, 40);
        assert_eq!(p.down, peak(200, 30));
        assert_eq!(p.up, peak(50, 10));
    }

    #[test]
    fn zero_traffic_has_no_peak() {
        let mut t = PeakTracker::default();
        assert_eq!(t.update(1, 0, 0, 5), PeakToday::default());
    }

    #[test]
    fn new_day_resets_peak() {
        let mut t = seeded();
        t.update(1, 200, 10, 30);
        let p = t.update(2, 5, 1, 50);
        assert_eq!(p.down, peak(5, 50));
        assert_eq!(p.up, peak(1, 50));
    }

    #[cfg(windows)]
    #[test]
    fn today_is_a_plausible_local_date() {
        let d = today(0);
        assert!((20_000_101..=21_001_231).contains(&d), "{d}");
        assert!((1..=12).contains(&(d / 100 % 100)), "{d}");
        assert!((1..=31).contains(&(d % 100)), "{d}");
    }

    #[cfg(not(windows))]
    #[test]
    fn today_counts_utc_days_since_epoch() {
        assert_eq!(today(86_400_000 * 3 + 1), 3);
    }
}
