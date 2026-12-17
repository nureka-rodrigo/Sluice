//! Per-app aggregation: turns per-process byte deltas into the per-app
//! snapshot served to clients.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use sluice_core::{AppId, AppInfo, Direction, Pid, RateEngine};
use sluice_ipc::{AppStat, Snapshot};

/// An app is listed only while it had traffic within this window.
pub const ACTIVE_WINDOW: Duration = Duration::from_secs(10);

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

    /// Close the current window: rate every app that moved bytes, then list
    /// the active apps, busiest first (ties by name).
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
        Snapshot { unix_ms, apps }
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
}
