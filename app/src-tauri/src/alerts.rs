//! Alerts from the service: which to list, which to raise a notification for,
//! and the summary of last week. What the user has seen, cleared or silenced is
//! kept here, per user.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sluice_core::{version_key, AppId};
use sluice_ipc::{Alert, AlertKind, AlertsReply, Scope, TrafficFilter, TrafficQuery, TrafficReply};
use tauri::{AppHandle, Manager};
use time::OffsetDateTime;

use crate::plan::{bytes_text, from_local, to_local};
use crate::prefs::{load_json, save_json, Prefs, PrefsState};

const EVERY: Duration = Duration::from_secs(30);
/// Alerts older than this when first seen wait in the list without notifying.
const FRESH_SECS: i64 = 10 * 60;
/// More new alerts than this at once are told as one.
const MANY: usize = 3;
/// As long as the service keeps them.
const KEEP_SECS: i64 = 31 * 86_400;
/// Most silenced programs kept.
const MAX_MUTED: usize = 500;

/// What is remembered between runs.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Seen {
    /// The newest alert already looked at for a notification.
    notified: i64,
    /// Everything up to this one has been cleared away.
    cleared: i64,
    /// Ones dismissed on their own, above `cleared`.
    ignored: Vec<i64>,
    /// Programs whose unusual uploads are not to be told, by version key.
    muted: Vec<String>,
    /// The Monday (as a Julian day) of the week last summed up.
    week: Option<i32>,
}

fn program(app: &str) -> String {
    version_key(&AppId(app.to_owned()))
}

impl Seen {
    /// Whether `alert` belongs in the list.
    fn lists(&self, alert: &Alert, now: i64) -> bool {
        alert.id > self.cleared
            && alert.at >= now - KEEP_SECS
            && !self.ignored.contains(&alert.id)
            && !(alert.kind == AlertKind::UnusualUpload
                && self.muted.contains(&program(&alert.app)))
    }

    /// The alerts in `cache` to notify about now.
    fn news<'a>(&self, cache: &'a [Alert], prefs: &Prefs, now: i64) -> Vec<&'a Alert> {
        cache
            .iter()
            .filter(|a| {
                a.id > self.notified
                    && a.at >= now - FRESH_SECS
                    && self.lists(a, now)
                    && match a.kind {
                        AlertKind::NewApp => prefs.notify_new_app,
                        AlertKind::UnusualUpload => prefs.notify_upload,
                    }
            })
            .collect()
    }

    /// Forget numbers that no longer mean anything.
    fn tidy(&mut self) {
        let cleared = self.cleared;
        self.ignored.retain(|&id| id > cleared);
    }

    /// The service's count started over: its history was deleted.
    fn start_over(&mut self) {
        self.notified = 0;
        self.cleared = 0;
        self.ignored.clear();
    }
}

#[derive(Default)]
struct Inner {
    seen: Seen,
    /// Alerts above `seen.cleared`, oldest first.
    cache: Vec<Alert>,
}

impl Inner {
    /// Where to ask from next.
    fn after(&self) -> i64 {
        self.cache.last().map_or(self.seen.cleared, |a| a.id)
    }

    /// Take in one page. `true` when there is more to ask for.
    fn take(&mut self, reply: AlertsReply, now: i64) -> bool {
        if reply.latest < self.after() {
            self.seen.start_over();
            self.cache.clear();
            return true;
        }
        self.cache.retain(|a| a.at >= now - KEEP_SECS);
        let more = reply.alerts.last().is_some_and(|a| a.id < reply.latest);
        let after = self.after();
        self.cache
            .extend(reply.alerts.into_iter().filter(|a| a.id > after));
        more
    }
}

/// Managed state: `AlertsState::new(path)`.
pub struct AlertsState {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl AlertsState {
    pub fn new(path: PathBuf) -> Self {
        let inner = Mutex::new(Inner {
            seen: load_json(&path),
            cache: Vec::new(),
        });
        Self { path, inner }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Change what is remembered, and save it. A failed save is only logged:
    /// the change still holds for this run.
    fn change(&self, change: impl FnOnce(&mut Seen)) {
        let mut inner = self.lock();
        let before = inner.seen.clone();
        change(&mut inner.seen);
        inner.seen.tidy();
        let cleared = inner.seen.cleared;
        inner.cache.retain(|a| a.id > cleared);
        if inner.seen != before {
            if let Err(e) = save_json(&self.path, &inner.seen) {
                eprintln!("could not save what has been seen: {e}");
            }
        }
    }

    /// The alerts to show, newest first.
    fn list(&self, now: i64) -> Vec<Alert> {
        let inner = self.lock();
        inner
            .cache
            .iter()
            .rev()
            .filter(|a| inner.seen.lists(a, now))
            .cloned()
            .collect()
    }
}

/// Title and body of the notification for one alert.
fn words(alert: &Alert) -> (String, String) {
    match alert.kind {
        AlertKind::NewApp => (
            "New app online".into(),
            format!("{} used the internet for the first time.", alert.name),
        ),
        AlertKind::UnusualUpload => (
            "Unusual upload".into(),
            format!(
                "{} uploaded {} in 10 minutes.",
                alert.name,
                bytes_text(alert.bytes)
            ),
        ),
    }
}

/// Title and body of last week's summary, or `None` for a week with nothing
/// to tell. The reply was read with the internet filter.
fn summary(reply: &TrafficReply) -> Option<(String, String)> {
    let scopes = &reply.scopes;
    let bytes = |a: i64, b: i64| u64::try_from(a.saturating_add(b)).unwrap_or(0);
    let up = bytes(scopes.internet.up, scopes.unclassified.up);
    let down = bytes(scopes.internet.down, scopes.unclassified.down);
    if up == 0 && down == 0 {
        return None;
    }
    // The row that folds the smaller apps has no path.
    let top: Vec<&str> = reply
        .apps
        .iter()
        .filter(|a| !a.app.is_empty())
        .take(3)
        .map(|a| a.name.as_str())
        .collect();
    let mut body = format!("↓ {} and ↑ {}.", bytes_text(down), bytes_text(up));
    if let Some((last, rest)) = top.split_last() {
        let names = if rest.is_empty() {
            (*last).to_string()
        } else {
            format!("{} and {last}", rest.join(", "))
        };
        body.push_str(&format!(" Most used by {names}."));
    }
    Some(("Last week on the internet".into(), body))
}

/// The Monday of the week `now` is in, locally, as its Julian day, and the
/// traffic to read for the week before it.
fn last_week(now: i64) -> (i32, TrafficQuery) {
    let today = to_local(now).date();
    let monday = today.to_julian_day() - i32::from(today.weekday().number_days_from_monday());
    let midnight = |julian| {
        let date = time::Date::from_julian_day(julian).unwrap_or(today);
        from_local(date.midnight())
    };
    let (start, end) = (midnight(monday - 7), midnight(monday));
    let offset = to_local(start).assume_utc().unix_timestamp() - start;
    let query = TrafficQuery {
        start,
        end,
        bucket_secs: 86_400,
        utc_offset_secs: offset,
        filter: TrafficFilter {
            scope: Some(Scope::Internet),
            ..TrafficFilter::default()
        },
    };
    (monday, query)
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

/// Read what is new from the service, and notify about it.
async fn poll(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AlertsState>();
    // Enough pages for all the service can hold, with room to start over.
    for _ in 0..20 {
        let after = state.lock().after();
        let reply = crate::daemon::alerts_query(after).await?;
        if !state.lock().take(reply, now()) {
            break;
        }
    }
    let prefs = app.state::<PrefsState>().get();
    let (news, newest) = {
        let inner = state.lock();
        let news: Vec<Alert> = inner
            .seen
            .news(&inner.cache, &prefs, now())
            .into_iter()
            .cloned()
            .collect();
        (news, inner.after())
    };
    state.change(|seen| seen.notified = seen.notified.max(newest));
    let shown = if news.len() > MANY {
        let title = format!("{} new alerts", news.len());
        crate::notify::show(app, &title, "Open Sluice to see them.")
    } else {
        news.iter().try_for_each(|alert| {
            let (title, body) = words(alert);
            crate::notify::show(app, &title, &body)
        })
    };
    // The alerts stay in the list either way.
    if let Err(e) = shown {
        eprintln!("{e}");
    }
    Ok(())
}

/// Once a week, on or after Monday: what last week came to.
async fn weekly(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AlertsState>();
    let (monday, query) = last_week(now());
    if state.lock().seen.week == Some(monday) {
        return Ok(());
    }
    if app.state::<PrefsState>().get().notify_weekly {
        let reply = crate::daemon::traffic_query(query).await?;
        if let Some((title, body)) = summary(&reply) {
            // One try: a PC that shows no notifications would be asked for
            // the week's traffic every round otherwise.
            if let Err(e) = crate::notify::show(app, &title, &body) {
                eprintln!("{e}");
            }
        }
    }
    state.change(|seen| seen.week = Some(monday));
    Ok(())
}

/// Watch for alerts for as long as the program runs.
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            // A service that does not answer is tried again next round.
            if poll(&app).await.is_ok() {
                if let Err(e) = weekly(&app).await {
                    eprintln!("could not sum up last week: {e}");
                }
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

#[tauri::command]
pub fn alerts_list(state: tauri::State<'_, AlertsState>) -> Vec<Alert> {
    state.list(now())
}

#[tauri::command]
pub fn alert_ignore(state: tauri::State<'_, AlertsState>, id: i64) {
    state.change(|seen| {
        if !seen.ignored.contains(&id) {
            seen.ignored.push(id);
        }
    });
}

#[tauri::command]
pub fn alerts_clear(state: tauri::State<'_, AlertsState>) {
    let newest = state.lock().after();
    state.change(|seen| seen.cleared = seen.cleared.max(newest));
}

/// Do not tell about unusual uploads by `app` again, in any version of it.
#[tauri::command]
pub fn alert_mute(state: tauri::State<'_, AlertsState>, app: String) {
    let key = program(&app);
    state.change(|seen| {
        if !seen.muted.contains(&key) && seen.muted.len() < MAX_MUTED {
            seen.muted.push(key);
        }
    });
}

#[tauri::command]
pub fn alert_unmute(state: tauri::State<'_, AlertsState>, program: String) {
    state.change(|seen| seen.muted.retain(|m| *m != program));
}

#[tauri::command]
pub fn alerts_muted(state: tauri::State<'_, AlertsState>) -> Vec<String> {
    state.lock().seen.muted.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_ipc::{ByteTotals, HistoryApp, ScopeTotals};

    const NOW: i64 = 1_800_000_000;

    fn alert(id: i64, at: i64, kind: AlertKind, app: &str) -> Alert {
        Alert {
            id,
            at,
            kind,
            app: app.into(),
            name: "A".into(),
            bytes: 250_000_000,
        }
    }

    fn page(alerts: Vec<Alert>, latest: i64) -> AlertsReply {
        AlertsReply { alerts, latest }
    }

    fn ids(alerts: &[Alert]) -> Vec<i64> {
        alerts.iter().map(|a| a.id).collect()
    }

    fn state(name: &str) -> AlertsState {
        let dir = std::env::temp_dir().join(format!("sluice-alerts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        AlertsState::new(dir.join("alerts.json"))
    }

    #[test]
    fn pages_are_gathered_until_the_newest() {
        let mut inner = Inner::default();
        let new = |id| alert(id, NOW, AlertKind::NewApp, r"c:\a.exe");
        assert!(inner.take(page(vec![new(1), new(2)], 3), NOW));
        assert_eq!(inner.after(), 2);
        assert!(!inner.take(page(vec![new(3)], 3), NOW));
        assert!(!inner.take(page(vec![], 3), NOW));
        assert_eq!(ids(&inner.cache), [1, 2, 3]);
        // The history was deleted and the count started over.
        inner.seen.notified = 3;
        assert!(inner.take(page(vec![], 1), NOW));
        assert_eq!((inner.after(), inner.seen.notified), (0, 0));
    }

    #[test]
    fn only_fresh_wanted_alerts_notify() {
        let cache = [
            alert(1, NOW - 3600, AlertKind::NewApp, r"c:\old.exe"),
            alert(2, NOW, AlertKind::NewApp, r"c:\a.exe"),
            alert(3, NOW, AlertKind::UnusualUpload, r"c:\app-1.0\a.exe"),
            alert(4, NOW, AlertKind::UnusualUpload, r"c:\b.exe"),
        ];
        let news = |seen: &Seen, prefs: &Prefs| -> Vec<i64> {
            seen.news(&cache, prefs, NOW).iter().map(|a| a.id).collect()
        };
        let all = Prefs::default();
        assert_eq!(news(&Seen::default(), &all), [2, 3, 4]);
        let seen = Seen {
            notified: 2,
            muted: vec![program(r"c:\app-1.1\a.exe")],
            ignored: vec![4],
            ..Seen::default()
        };
        assert!(news(&seen, &all).is_empty());
        let quiet = Prefs {
            notify_new_app: false,
            ..Prefs::default()
        };
        assert_eq!(news(&Seen::default(), &quiet), [3, 4]);
    }

    #[test]
    fn ignoring_clearing_and_silencing_are_remembered() {
        let state = state("remember");
        let new = |id, kind, app| alert(id, NOW, kind, app);
        state.lock().take(
            page(
                vec![
                    new(1, AlertKind::NewApp, r"c:\a.exe"),
                    new(2, AlertKind::UnusualUpload, r"c:\up.exe"),
                    new(3, AlertKind::NewApp, r"c:\c.exe"),
                ],
                3,
            ),
            NOW,
        );
        state.change(|s| s.ignored.push(1));
        assert_eq!(ids(&state.list(NOW)), [3, 2]);
        state.change(|s| s.muted.push(program(r"c:\up.exe")));
        assert_eq!(ids(&state.list(NOW)), [3]);
        state.change(|s| s.cleared = 3);
        assert!(state.list(NOW).is_empty());

        let again = AlertsState::new(state.path.clone());
        let inner = again.lock();
        assert_eq!(inner.seen.cleared, 3);
        assert!(inner.seen.ignored.is_empty(), "nothing left to ignore");
        assert_eq!(inner.after(), 3);
        let _ = std::fs::remove_dir_all(state.path.parent().unwrap());
    }

    #[test]
    fn notifications_say_what_happened() {
        let upload = alert(1, NOW, AlertKind::UnusualUpload, r"c:\a.exe");
        assert_eq!(words(&upload).1, "A uploaded 250 MB in 10 minutes.");
        let new = alert(1, NOW, AlertKind::NewApp, r"c:\a.exe");
        assert_eq!(words(&new).0, "New app online");
    }

    #[test]
    fn the_summary_gives_totals_and_the_top_three() {
        let app = |app: &str, name: &str| HistoryApp {
            app: app.into(),
            name: name.into(),
            up: 0,
            down: 0,
        };
        let mut reply = TrafficReply::default();
        assert_eq!(summary(&reply), None);
        reply.scopes = ScopeTotals {
            internet: ByteTotals {
                up: 1_000_000_000,
                down: 11_000_000_000,
            },
            local: ByteTotals { up: 9, down: 9 },
            unclassified: ByteTotals {
                up: 0,
                down: 1_000_000_000,
            },
        };
        reply.apps = vec![
            app("s", "Steam"),
            app("", "Other"),
            app("c", "Chrome"),
            app("d", "Discord"),
            app("e", "Edge"),
        ];
        assert_eq!(
            summary(&reply).unwrap().1,
            "↓ 12.0 GB and ↑ 1.0 GB. Most used by Steam, Chrome and Discord."
        );
        reply.apps.truncate(1);
        assert!(summary(&reply).unwrap().1.ends_with("Most used by Steam."));
    }

    #[test]
    fn last_week_is_seven_local_days() {
        // Mid July: no clock change nearby.
        let (monday, query) = last_week(1_784_116_800);
        assert_eq!(to_local(query.end).weekday(), time::Weekday::Monday);
        assert_eq!(to_local(query.end).date().to_julian_day(), monday);
        assert_eq!(query.end - query.start, 7 * 86_400);
        assert_eq!((query.end + query.utc_offset_secs) % 86_400, 0);
        assert_eq!(query.filter.scope, Some(Scope::Internet));
    }
}
