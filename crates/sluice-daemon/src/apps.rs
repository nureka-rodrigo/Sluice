//! Per-app aggregation: turns per-process byte deltas into the per-app
//! snapshot served to clients.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use sluice_core::{AppId, AppInfo, Counter, Direction, Pid, RateEngine};
use sluice_ipc::{AppStat, Snapshot};

/// An app is listed only while it had traffic within this window.
pub const ACTIVE_WINDOW: Duration = Duration::from_secs(10);

/// Most apps listed, busiest first.
pub const MAX_APPS: usize = 500;
/// Longest app name listed, in characters.
pub const MAX_NAME_CHARS: usize = 256;
/// Longest app path listed, in characters.
pub const MAX_PATH_CHARS: usize = 1024;
/// Most PIDs listed per app.
pub const MAX_PIDS: usize = 32;

/// Room kept in a frame for everything but the app rows: the response tag,
/// `unix_ms`, and the `peak_today`, `session_total`, `daemon` and
/// `connections` (counts) fields (about 300 bytes at their widest).
const ENVELOPE_BYTES: usize = 1024;

/// Trimming is logged at most this often.
const TRIM_WARNING_EVERY: Duration = Duration::from_secs(60);

struct Entry {
    name: String,
    /// PIDs that moved bytes, with when each last did.
    pids: BTreeMap<Pid, Instant>,
    last_active: Instant,
}

/// Groups process traffic by app and reports rates, totals and the PIDs of
/// every app that is currently active.
#[derive(Default)]
pub struct AppTable {
    engine: RateEngine<AppId>,
    entries: HashMap<AppId, Entry>,
    last_trim_warning: Option<Instant>,
}

impl AppTable {
    pub fn record(
        &mut self,
        info: &AppInfo,
        pid: Pid,
        direction: Direction,
        bytes: u64,
        now: Instant,
    ) {
        self.engine.record(info.app.clone(), direction, bytes);
        let entry = self
            .entries
            .entry(info.app.clone())
            .or_insert_with(|| Entry {
                name: info.name.clone(),
                pids: BTreeMap::new(),
                last_active: now,
            });
        entry.name.clone_from(&info.name);
        entry.last_active = entry.last_active.max(now);
        let seen = entry.pids.entry(pid).or_insert(now);
        *seen = (*seen).max(now);
    }

    /// Bytes moved by every app since the table was created, including
    /// apps that have left the snapshot list (saturating).
    pub fn session_total(&self) -> Counter {
        self.engine.grand_total()
    }

    /// Close the current window: rate every app that moved bytes, then list
    /// the active apps, busiest first (ties by name).
    ///
    /// The list is trimmed to fit in one frame (a snapshot that does not
    /// encode reaches no client): names, paths and PID lists are capped,
    /// and only the busiest [`MAX_APPS`] apps that fit are kept.
    pub fn tick(&mut self, elapsed: Duration, now: Instant, unix_ms: u64) -> Snapshot {
        let rates: HashMap<AppId, _> = self.engine.tick(elapsed).into_iter().collect();

        self.entries
            .retain(|_, e| now.saturating_duration_since(e.last_active) < ACTIVE_WINDOW);

        let mut apps: Vec<AppStat> = self
            .entries
            .iter_mut()
            .map(|(app, e)| {
                e.pids
                    .retain(|_, seen| now.saturating_duration_since(*seen) < ACTIVE_WINDOW);
                AppStat {
                    app: app.clone(),
                    name: e.name.clone(),
                    pids: e.pids.keys().copied().collect(),
                    rate: rates.get(app).copied().unwrap_or_default(),
                    total: self.engine.total(app),
                }
            })
            .collect();
        apps.sort_by(|a, b| {
            let busy = |s: &AppStat| s.rate.up_bps.saturating_add(s.rate.down_bps);
            busy(b)
                .cmp(&busy(a))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.app.cmp(&b.app))
        });
        let trimmed = trim(&mut apps);
        if trimmed
            && self
                .last_trim_warning
                .is_none_or(|t| now.saturating_duration_since(t) >= TRIM_WARNING_EVERY)
        {
            self.last_trim_warning = Some(now);
            tracing::warn!("snapshot trimmed to fit: too many apps, PIDs or overlong names");
        }
        Snapshot {
            unix_ms,
            apps,
            session_total: self.session_total(),
            ..Snapshot::default()
        }
    }
}

/// Apply the snapshot caps to `apps` (sorted busiest first). Returns
/// whether anything was cut.
fn trim(apps: &mut Vec<AppStat>) -> bool {
    let mut trimmed = apps.len() > MAX_APPS;
    apps.truncate(MAX_APPS);
    let mut budget = sluice_ipc::MAX_FRAME - ENVELOPE_BYTES;
    let mut keep = apps.len();
    for (i, app) in apps.iter_mut().enumerate() {
        trimmed |= truncate_chars(&mut app.name, MAX_NAME_CHARS);
        trimmed |= truncate_chars(&mut app.app.0, MAX_PATH_CHARS);
        trimmed |= app.pids.len() > MAX_PIDS;
        app.pids.truncate(MAX_PIDS);
        // The encoded row plus its 4-byte prefix: at least the row and the
        // comma after it.
        let size = sluice_ipc::encode(app).map_or(usize::MAX, |frame| frame.len());
        if size > budget {
            keep = i;
            trimmed = true;
            break;
        }
        budget -= size;
    }
    apps.truncate(keep);
    trimmed
}

/// Cut `s` to at most `max` characters. Returns whether it was cut.
pub fn truncate_chars(s: &mut String, max: usize) -> bool {
    match s.char_indices().nth(max) {
        Some((end, _)) => {
            s.truncate(end);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(path: &str, name: &str) -> AppInfo {
        AppInfo {
            app: AppId(path.to_owned()),
            name: name.to_owned(),
        }
    }

    const SEC: Duration = Duration::from_secs(1);

    #[test]
    fn groups_pids_of_one_app() {
        let t0 = Instant::now();
        let chrome = info("c:\\chrome.exe", "Chrome");
        let mut table = AppTable::default();
        table.record(&chrome, 2, Direction::Down, 3_000, t0);
        table.record(&chrome, 1, Direction::Down, 1_000, t0);
        table.record(&chrome, 1, Direction::Up, 500, t0);

        let snap = table.tick(SEC, t0, 42);

        assert_eq!(snap.unix_ms, 42);
        assert_eq!(snap.apps.len(), 1);
        let app = &snap.apps[0];
        assert_eq!(app.name, "Chrome");
        assert_eq!(app.pids, vec![1, 2]);
        assert_eq!(app.rate.down_bps, 4_000);
        assert_eq!(app.rate.up_bps, 500);
    }

    #[test]
    fn sorts_by_total_rate_desc() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(&info("a", "Slow"), 1, Direction::Down, 100, t0);
        table.record(&info("b", "Fast"), 2, Direction::Down, 900, t0);
        table.record(&info("c", "Mid"), 3, Direction::Up, 500, t0);

        let snap = table.tick(SEC, t0, 0);

        let names: Vec<_> = snap.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Fast", "Mid", "Slow"]);
    }

    #[test]
    fn ties_sort_by_name() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(&info("b", "Beta"), 1, Direction::Down, 100, t0);
        table.record(&info("a", "Alpha"), 2, Direction::Down, 100, t0);

        let snap = table.tick(SEC, t0, 0);

        let names: Vec<_> = snap.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Alpha", "Beta"]);
    }

    #[test]
    fn drops_after_active_window() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(&info("a", "App"), 7, Direction::Down, 100, t0);

        assert_eq!(table.tick(SEC, t0 + SEC, 0).apps.len(), 1);
        assert!(table.tick(SEC, t0 + 11 * SEC, 0).apps.is_empty());
    }

    #[test]
    fn total_survives_dropout() {
        let t0 = Instant::now();
        let app = info("a", "App");
        let mut table = AppTable::default();
        table.record(&app, 7, Direction::Up, 100, t0);
        assert!(table.tick(SEC, t0 + 11 * SEC, 0).apps.is_empty());

        table.record(&app, 7, Direction::Up, 50, t0 + 12 * SEC);
        let snap = table.tick(SEC, t0 + 12 * SEC, 0);

        assert_eq!(snap.apps[0].total.up, 150);
    }

    #[test]
    fn session_total_survives_idle_apps() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(&info("a", "App"), 7, Direction::Down, 1_000, t0);

        let snap = table.tick(SEC, t0 + 11 * SEC, 0);

        assert!(snap.apps.is_empty());
        assert_eq!(snap.session_total, Counter { up: 0, down: 1_000 });
    }

    #[test]
    fn zero_rate_still_listed_within_window() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(&info("a", "App"), 7, Direction::Down, 100, t0);
        table.tick(SEC, t0 + SEC, 0);

        let snap = table.tick(SEC, t0 + 2 * SEC, 0);

        assert_eq!(snap.apps.len(), 1);
        assert_eq!(snap.apps[0].rate.down_bps, 0);
        assert_eq!(snap.apps[0].total.down, 100);
    }

    #[test]
    fn pids_expire_individually_and_return_empty_when_app_drops() {
        let t0 = Instant::now();
        let app = info("a", "App");
        let mut table = AppTable::default();
        table.record(&app, 1, Direction::Down, 10, t0);
        table.record(&app, 2, Direction::Down, 10, t0 + 8 * SEC);

        let snap = table.tick(SEC, t0 + 11 * SEC, 0);
        assert_eq!(snap.apps[0].pids, vec![2]);

        // The app comes back with only pid 3: no stale pids from before.
        assert!(table.tick(SEC, t0 + 30 * SEC, 0).apps.is_empty());
        table.record(&app, 3, Direction::Down, 10, t0 + 31 * SEC);
        let snap = table.tick(SEC, t0 + 31 * SEC, 0);
        assert_eq!(snap.apps[0].pids, vec![3]);
    }

    /// However wild the table, the snapshot must fit in one frame: a frame
    /// that does not encode reaches no client at all.
    #[test]
    fn pathological_table_fits_in_a_frame() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        for i in 0..2_000u32 {
            let path = format!("C:\\{i}\\{}", "\u{6f22}".repeat(1_000));
            let app = info(&path, &"\u{5b57}".repeat(1_000));
            for pid in 0..100 {
                table.record(&app, i * 100 + pid, Direction::Down, u64::from(i) + 1, t0);
            }
        }

        let mut snap = table.tick(SEC, t0, u64::MAX);
        // The widest values the other fields can take.
        let widest = sluice_ipc::Peak {
            bps: u64::MAX,
            unix_ms: u64::MAX,
        };
        snap.peak_today = sluice_ipc::PeakToday {
            down: widest,
            up: widest,
        };
        snap.session_total = Counter {
            up: u64::MAX,
            down: u64::MAX,
        };
        snap.daemon = sluice_ipc::DaemonStats {
            mem_bytes: u64::MAX,
            cpu_pct: -1.234_567_9e-30,
        };

        let frame = sluice_ipc::encode(&sluice_ipc::Response::Snapshot {
            snapshot: snap.clone(),
        })
        .expect("snapshot does not fit in a frame");
        assert!(frame.len() <= sluice_ipc::MAX_FRAME + 4);
        assert!(!snap.apps.is_empty() && snap.apps.len() <= MAX_APPS);
        for app in &snap.apps {
            assert!(app.name.chars().count() <= MAX_NAME_CHARS);
            assert!(app.app.0.chars().count() <= MAX_PATH_CHARS);
            assert!(app.pids.len() <= MAX_PIDS);
        }
        // The busiest apps are the ones kept.
        assert_eq!(snap.apps[0].rate.down_bps, 2_000 * 100);
    }

    #[test]
    fn caps_cut_on_char_boundaries() {
        let t0 = Instant::now();
        let mut table = AppTable::default();
        table.record(
            &info(&"\u{e9}".repeat(2_000), &"\u{e9}".repeat(300)),
            1,
            Direction::Up,
            1,
            t0,
        );

        let snap = table.tick(SEC, t0, 0);

        assert_eq!(snap.apps[0].name, "\u{e9}".repeat(MAX_NAME_CHARS));
        assert_eq!(snap.apps[0].app.0, "\u{e9}".repeat(MAX_PATH_CHARS));
    }
}
