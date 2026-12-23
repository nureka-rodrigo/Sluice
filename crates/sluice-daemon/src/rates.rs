//! Each app's rates over the last few minutes, one value a second, kept in
//! memory.
//!
//! The window draws every app as a stream that flows over the last minutes.
//! Without this it would open empty and fill up while the user waits. It is
//! not saved: after a restart of the service the streams start anew.

use std::collections::{HashMap, VecDeque};

use sluice_core::AppId;
use sluice_ipc::{AppRates, AppStat, RecentRates};

/// How many ticks are kept, one a second.
pub const TICKS: usize = 360;

/// Most apps with a row of their own. The others share one.
const MAX_APPS: usize = 64;

/// Up and down at every tick kept, oldest first.
#[derive(Debug, Default)]
struct Columns {
    up: VecDeque<u64>,
    down: VecDeque<u64>,
}

#[derive(Debug, Default)]
pub struct RateRing {
    /// Unix milliseconds of each tick.
    at: VecDeque<u64>,
    apps: HashMap<AppId, (String, Columns)>,
    /// What the apps without a row moved.
    rest: Columns,
}

impl Columns {
    /// As long as `ticks`, all zero.
    fn quiet(ticks: usize) -> Self {
        Self {
            up: vec![0; ticks].into(),
            down: vec![0; ticks].into(),
        }
    }

    fn push(&mut self, up: u64, down: u64) {
        self.up.push_back(up);
        self.down.push_back(down);
        if self.up.len() > TICKS {
            self.up.pop_front();
            self.down.pop_front();
        }
    }

    fn drop_newest(&mut self) {
        self.up.pop_back();
        self.down.pop_back();
    }

    /// Add another set of the same length.
    fn absorb(&mut self, other: &Self) {
        for (mine, theirs) in [(&mut self.up, &other.up), (&mut self.down, &other.down)] {
            for (m, t) in mine.iter_mut().zip(theirs) {
                *m = m.saturating_add(*t);
            }
        }
    }

    fn total(&self) -> u64 {
        self.up
            .iter()
            .chain(&self.down)
            .fold(0, |sum, v| sum.saturating_add(*v))
    }
}

impl RateRing {
    /// Note every app's rate at `unix_ms`. Call once per tick.
    pub fn push(&mut self, unix_ms: u64, apps: &[AppStat]) {
        // The clock was set back. What came after this moment is out of order now.
        while self.at.back().is_some_and(|last| *last >= unix_ms) {
            self.at.pop_back();
            self.rest.drop_newest();
            for (_, columns) in self.apps.values_mut() {
                columns.drop_newest();
            }
        }
        let before = self.at.len();
        self.at.push_back(unix_ms);
        if self.at.len() > TICKS {
            self.at.pop_front();
        }
        let mut now: HashMap<&AppId, &AppStat> = apps
            .iter()
            .filter(|a| a.rate.up_bps > 0 || a.rate.down_bps > 0)
            .map(|a| (&a.app, a))
            .collect();
        for (id, (_, columns)) in &mut self.apps {
            let rate = now.remove(id).map(|a| a.rate).unwrap_or_default();
            columns.push(rate.up_bps, rate.down_bps);
        }
        self.rest.push(0, 0);
        self.apps.retain(|_, (_, columns)| columns.total() > 0);

        // Newcomers, the busiest first, so that a full table drops the least.
        let busy = |a: &AppStat| a.rate.up_bps.saturating_add(a.rate.down_bps);
        let mut newcomers: Vec<&AppStat> = now.into_values().collect();
        newcomers.sort_by_key(|a| (std::cmp::Reverse(busy(a)), a.app.clone()));
        for a in newcomers {
            let mut columns = Columns::quiet(before);
            columns.push(a.rate.up_bps, a.rate.down_bps);
            if self.apps.len() >= MAX_APPS {
                let quietest = self
                    .apps
                    .iter()
                    .map(|(id, (_, c))| (c.total(), id))
                    .min()
                    .map(|(total, id)| (total, id.clone()));
                match quietest {
                    Some((total, id)) if total < busy(a) => {
                        if let Some((_, c)) = self.apps.remove(&id) {
                            self.rest.absorb(&c);
                        }
                    }
                    _ => {
                        self.rest.absorb(&columns);
                        continue;
                    }
                }
            }
            self.apps.insert(a.app.clone(), (a.name.clone(), columns));
        }
    }

    pub fn reply(&self) -> RecentRates {
        let row = |app: AppId, name: String, c: &Columns| AppRates {
            app,
            name,
            up: c.up.iter().copied().collect(),
            down: c.down.iter().copied().collect(),
        };
        let mut apps: Vec<(u64, AppRates)> = self
            .apps
            .iter()
            .map(|(id, (name, c))| (c.total(), row(id.clone(), name.clone(), c)))
            .collect();
        apps.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.app.cmp(&y.app)));
        let mut apps: Vec<AppRates> = apps.into_iter().map(|(_, r)| r).collect();
        if self.rest.total() > 0 {
            apps.push(row(AppId(String::new()), "Other".into(), &self.rest));
        }
        RecentRates {
            at: self.at.iter().copied().collect(),
            apps,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::Rate;

    fn app(name: &str, up_bps: u64, down_bps: u64) -> AppStat {
        AppStat {
            app: AppId(format!("c:\\{name}.exe")),
            name: name.into(),
            pids: vec![],
            rate: Rate { up_bps, down_bps },
            total: Default::default(),
        }
    }

    fn row<'a>(r: &'a RecentRates, name: &str) -> &'a AppRates {
        r.apps.iter().find(|a| a.name == name).expect("a row")
    }

    #[test]
    fn an_app_that_joins_later_lines_up_with_the_ticks() {
        let mut ring = RateRing::default();
        ring.push(1_000, &[app("chrome", 1, 10)]);
        ring.push(2_000, &[app("chrome", 2, 20), app("teams", 5, 6)]);
        ring.push(3_000, &[app("teams", 7, 8)]);

        let r = ring.reply();

        assert_eq!(r.at, [1_000, 2_000, 3_000]);
        assert_eq!(row(&r, "chrome").up, [1, 2, 0]);
        assert_eq!(row(&r, "chrome").down, [10, 20, 0]);
        assert_eq!(row(&r, "teams").up, [0, 5, 7]);
        assert_eq!(row(&r, "teams").down, [0, 6, 8]);
    }

    #[test]
    fn only_the_last_minutes_are_kept_and_quiet_apps_leave() {
        let mut ring = RateRing::default();
        ring.push(0, &[app("gone", 1, 1), app("idle", 0, 0)]);
        assert!(ring.reply().apps.iter().all(|a| a.name != "idle"));
        for s in 1..=TICKS as u64 {
            ring.push(s * 1_000, &[app("chrome", 0, 3)]);
        }

        let r = ring.reply();

        assert_eq!(r.at.len(), TICKS);
        assert_eq!(r.at.first(), Some(&1_000));
        let names: Vec<_> = r.apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["chrome"]);
        assert_eq!(r.apps[0].down.len(), TICKS);
    }

    #[test]
    fn a_clock_set_back_drops_the_ticks_after_that_moment() {
        let mut ring = RateRing::default();
        for s in 100..105 {
            ring.push(s * 1_000, &[app("chrome", 1, s)]);
        }
        ring.push(102_500, &[app("chrome", 1, 7)]);

        let r = ring.reply();
        assert_eq!(r.at, [100_000, 101_000, 102_000, 102_500]);
        assert_eq!(row(&r, "chrome").down, [100, 101, 102, 7]);

        // By hours, as when Windows corrects it after a start.
        ring.push(5_000, &[app("teams", 1, 1)]);

        let r = ring.reply();
        assert_eq!(r.at, [5_000]);
        assert_eq!(r.apps.len(), 1);
        assert_eq!(row(&r, "teams").down, [1]);
    }

    #[test]
    fn the_busiest_app_comes_first() {
        let mut ring = RateRing::default();
        ring.push(
            0,
            &[app("small", 1, 1), app("big", 0, 90), app("mid", 30, 0)],
        );
        let names: Vec<_> = ring.reply().apps.into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["big", "mid", "small"]);
    }

    #[test]
    fn apps_past_the_limit_share_a_row_and_no_traffic_is_lost() {
        let mut ring = RateRing::default();
        let many: Vec<_> = (0..MAX_APPS as u64 + 10)
            .map(|i| app(&format!("app{i}"), 1, i + 1))
            .collect();
        ring.push(0, &many);
        // A busy newcomer gets a row even when all are taken.
        ring.push(1_000, &[app("late", 0, 5_000)]);

        let r = ring.reply();

        assert_eq!(r.apps.len(), MAX_APPS + 1);
        assert_eq!(r.apps[0].name, "late");
        let rest = r.apps.last().unwrap();
        assert_eq!(rest.app, AppId(String::new()));
        let sent: u64 = many.iter().map(|a| a.rate.down_bps).sum();
        assert_eq!(r.apps.iter().map(|a| a.down[0]).sum::<u64>(), sent);
        assert_eq!(
            r.apps.iter().map(|a| a.up[0]).sum::<u64>(),
            many.len() as u64
        );
        assert_eq!(r.apps.iter().map(|a| a.down[1]).sum::<u64>(), 5_000);
    }
}
