//! Alerts from the service: which to list, which to raise a notification for,
//! and the summary of last week. What the user has seen, cleared or silenced is
//! kept here, per user.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sluice_core::{version_key, AppId};
use sluice_ipc::{
    Alert, AlertKind, AlertsReply, LimitsReply, Scope, TrafficFilter, TrafficQuery, TrafficReply,
};
use tauri::{AppHandle, Manager};
use time::{OffsetDateTime, UtcOffset};

use crate::plan::{bytes_text, from_local_with, offset_at};
use crate::prefs::{load_json, save_json, Prefs, PrefsState};

/// The longest a notification waits for a program's signature to be checked.
const SIGNATURE_WAIT: Duration = Duration::from_secs(3);

const EVERY: Duration = Duration::from_secs(30);
/// Alerts older than this when first seen wait in the list without notifying.
const FRESH_SECS: i64 = 10 * 60;
/// More new alerts than this at once are told as one.
const MANY: usize = 3;
/// How long after its alert a new program's block is surely there.
const BLOCK_FOLLOWS: Duration = Duration::from_secs(5);
/// As long as the service keeps them.
const KEEP_SECS: i64 = 31 * 86_400;
/// Most alerts of each kind held, as many as the service keeps.
const MAX_HELD: usize = 500;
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
                        AlertKind::DnsChanged
                        | AlertKind::ProxyChanged
                        | AlertKind::HostsChanged => prefs.notify_system,
                        AlertKind::NewDevice => prefs.notify_device,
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

/// An alert as the window gets it: with what tells its program apart, as the
/// path changes with an update.
#[derive(Serialize)]
pub struct Listed {
    #[serde(flatten)]
    alert: Alert,
    program: String,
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
        self.bound();
        if !more {
            // Everything there is is here, so an ignored number that is not
            // belongs to an alert that has gone.
            let cache = &self.cache;
            self.seen
                .ignored
                .retain(|id| cache.iter().any(|a| a.id == *id));
        }
        more
    }

    /// Hold no more of each kind than the service does.
    fn bound(&mut self) {
        let mut held = [0usize; 6];
        let mut keep: Vec<bool> = self
            .cache
            .iter()
            .rev()
            .map(|a| {
                let n = &mut held[match a.kind {
                    AlertKind::NewApp => 0,
                    AlertKind::UnusualUpload => 1,
                    AlertKind::DnsChanged => 2,
                    AlertKind::ProxyChanged => 3,
                    AlertKind::HostsChanged => 4,
                    AlertKind::NewDevice => 5,
                }];
                *n += 1;
                *n <= MAX_HELD
            })
            .collect();
        self.cache.retain(|_| keep.pop().unwrap_or(true));
    }
}

/// Managed state: `AlertsState::new(path)`.
pub struct AlertsState {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl AlertsState {
    /// Whether a new-app alert names `app`.
    pub fn has_new_app(&self, app: &str) -> bool {
        self.lock()
            .cache
            .iter()
            .any(|a| a.kind == AlertKind::NewApp && a.app == app)
    }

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
        self.save_if_changed(&inner.seen, &before);
    }

    /// Take in one page from the service. `true` when there is more.
    fn take(&self, reply: AlertsReply, now: i64) -> bool {
        let mut inner = self.lock();
        let before = inner.seen.clone();
        let more = inner.take(reply, now);
        self.save_if_changed(&inner.seen, &before);
        more
    }

    fn save_if_changed(&self, seen: &Seen, before: &Seen) {
        if seen != before {
            if let Err(e) = save_json(&self.path, seen) {
                eprintln!("could not save what has been seen: {e}");
            }
        }
    }

    /// Clear everything up to `shown`, the newest on screen: one that came in
    /// since has not been seen.
    fn clear(&self, shown: i64) {
        let upto = shown.min(self.lock().after());
        self.change(|seen| seen.cleared = seen.cleared.max(upto));
    }

    /// The alerts to show, newest first.
    fn list(&self, now: i64) -> Vec<Listed> {
        let inner = self.lock();
        inner
            .cache
            .iter()
            .rev()
            .filter(|a| inner.seen.lists(a, now))
            .map(|a| Listed {
                program: program(&a.app),
                alert: a.clone(),
            })
            .collect()
    }
}

/// Title and body of the notification for one alert.
/// What one toast for many alerts says, `held` of them of blocked programs.
fn grouped(held: usize) -> String {
    match held {
        0 => "Open Sluice to see them.".into(),
        1 => "1 new program was blocked. Open Sluice to see them.".into(),
        n => format!("{n} new programs were blocked. Open Sluice to see them."),
    }
}

/// Whether `alert` is of a new program that is blocked for being new.
fn held_back(alert: &Alert, limits: Option<&LimitsReply>) -> bool {
    alert.kind == AlertKind::NewApp
        && limits.is_some_and(|l| {
            l.rules
                .iter()
                .any(|r| r.for_new && r.blocked && r.active && r.app == alert.app)
        })
}

fn words(alert: &Alert, blocked: bool) -> (String, String) {
    match alert.kind {
        AlertKind::NewApp => (
            "New app online".into(),
            if blocked {
                format!(
                    "{} was new, so Sluice blocked it. Open Sluice to allow it.",
                    alert.name
                )
            } else {
                format!("{} used the internet for the first time.", alert.name)
            },
        ),
        AlertKind::DnsChanged => (
            "DNS server changed".into(),
            match alert.bytes {
                0 => format!("A new DNS server was set: {}.", alert.name),
                n => format!("{n} new DNS servers were set."),
            },
        ),
        AlertKind::ProxyChanged => (
            "Proxy changed".into(),
            // Its value is one user's, and every user reads the alerts.
            "A user's proxy settings changed. Check them in Windows Settings.".into(),
        ),
        AlertKind::HostsChanged => (
            "Hosts file changed".into(),
            match alert.bytes {
                0 if alert.name.is_empty() => "The hosts file changed.".into(),
                0 => format!("A line was added to the hosts file: {}.", alert.name),
                n => format!("{n} lines were added to the hosts file."),
            },
        ),
        AlertKind::NewDevice => (
            "New device on your network".into(),
            match alert.bytes {
                0 => format!(
                    "Sluice has not seen this device here before: {}.",
                    alert.name
                ),
                n => format!("{n} devices not seen here before."),
            },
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
    // Versions of one program are one row here. The row that folds the smaller
    // apps has no path.
    let mut programs: Vec<(String, &str, u64)> = Vec::new();
    for a in reply.apps.iter().filter(|a| !a.app.is_empty()) {
        let key = program(&a.app);
        let total = bytes(a.up, a.down);
        match programs.iter_mut().find(|p| p.0 == key) {
            Some(p) => p.2 = p.2.saturating_add(total),
            None => programs.push((key, &a.name, total)),
        }
    }
    programs.sort_by_key(|p| std::cmp::Reverse(p.2));
    let top: Vec<&str> = programs.iter().take(3).map(|p| p.1).collect();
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
fn last_week(now: i64, offset: impl Fn(OffsetDateTime) -> UtcOffset) -> (i32, TrafficQuery) {
    let utc = OffsetDateTime::from_unix_timestamp(now).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let today = utc.to_offset(offset(utc)).date();
    let monday = today.to_julian_day() - i32::from(today.weekday().number_days_from_monday());
    let date = time::Date::from_julian_day(monday - 7).unwrap_or(today);
    let start = from_local_with(date.midnight(), &offset);
    let at_start = date.midnight().assume_utc().unix_timestamp() - start;
    let query = TrafficQuery {
        start,
        // Seven days of the offset at the start: in a week the clocks change,
        // the next midnight is an hour off and would read an eighth day.
        end: start + 7 * 86_400,
        bucket_secs: 86_400,
        utc_offset_secs: at_start,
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
        if !state.take(reply, now()) {
            break;
        }
    }
    let prefs = app.state::<PrefsState>().get();
    let (mut news, newest) = {
        let inner = state.lock();
        // A blocked program is told of even with new-app alerts off.
        let asked = Prefs {
            notify_new_app: true,
            ..prefs
        };
        let news: Vec<Alert> = inner
            .seen
            .news(&inner.cache, &asked, now())
            .into_iter()
            .cloned()
            .collect();
        (news, inner.after())
    };
    state.change(|seen| seen.notified = seen.notified.max(newest));
    // To say which new programs were blocked. Unread, none is called blocked.
    let mut limits = None;
    if news.iter().any(|a| a.kind == AlertKind::NewApp) {
        limits = sluice_ipc::client::query_limits().await.ok();
        if limits.as_ref().is_some_and(|l| l.block_new) {
            // The block follows the alert by a moment.
            tokio::time::sleep(BLOCK_FOLLOWS).await;
            limits = sluice_ipc::client::query_limits().await.ok();
        }
    }
    news.retain(|a| {
        a.kind != AlertKind::NewApp || prefs.notify_new_app || held_back(a, limits.as_ref())
    });
    let shown = if news.len() > MANY {
        let title = format!("{} new alerts", news.len());
        let held = news
            .iter()
            .filter(|a| held_back(a, limits.as_ref()))
            .count();
        crate::notify::show(app, &title, &grouped(held))
    } else {
        // Each on its own: one that fails does not stop the rest.
        let mut all = Ok(());
        for alert in &news {
            let (title, mut body) = words(alert, held_back(alert, limits.as_ref()));
            if alert.kind == AlertKind::NewApp {
                // A slow disk must not hold the notification back.
                let note = crate::signature::note(alert.app.clone());
                if let Ok(Some(note)) = tokio::time::timeout(SIGNATURE_WAIT, note).await {
                    body = format!("{body} {note}");
                }
            }
            all = all.and(crate::notify::show(app, &title, &body));
        }
        all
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
    let (monday, query) = last_week(now(), offset_at);
    // A later week already summed up counts too, as after a flight west. Far
    // later means the clock was wrong then.
    let told = state.lock().seen.week;
    if told.is_some_and(|week| (monday..=monday + 7).contains(&week)) {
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
pub fn alerts_list(state: tauri::State<'_, AlertsState>) -> Vec<Listed> {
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
pub fn alerts_clear(state: tauri::State<'_, AlertsState>, shown: i64) {
    state.clear(shown);
}

/// The key of each path, to tell which limit is on the program of an alert.
#[tauri::command]
pub fn program_keys(apps: Vec<String>) -> Vec<String> {
    apps.iter().map(|app| program(app)).collect()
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

    fn listed(state: &AlertsState) -> Vec<i64> {
        state.list(NOW).iter().map(|a| a.alert.id).collect()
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
        state.take(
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
        assert_eq!(listed(&state), [3, 2]);
        state.change(|s| s.muted.push(program(r"c:\up.exe")));
        assert_eq!(listed(&state), [3]);
        // Number 3 came in after the list on screen was read.
        state.clear(2);
        assert_eq!(listed(&state), [3]);
        state.clear(99);
        assert!(state.list(NOW).is_empty());

        let again = AlertsState::new(state.path.clone());
        let inner = again.lock();
        assert_eq!(inner.seen.cleared, 3);
        assert!(inner.seen.ignored.is_empty(), "nothing left to ignore");
        assert_eq!(inner.after(), 3);
        let _ = std::fs::remove_dir_all(state.path.parent().unwrap());
    }

    #[test]
    fn a_new_count_is_saved_and_old_numbers_are_dropped() {
        let state = state("count");
        let new = |id| alert(id, NOW, AlertKind::NewApp, r"c:\a.exe");
        state.take(page(vec![new(1), new(2), new(3)], 3), NOW);
        state.clear(2);
        state.change(|s| s.ignored.push(9));
        state.take(page(vec![], 3), NOW);
        assert!(state.lock().seen.ignored.is_empty());
        // The history was deleted: the file must not keep the old number.
        assert!(state.take(page(vec![], 0), NOW));
        assert_eq!(AlertsState::new(state.path.clone()).lock().after(), 0);
        let _ = std::fs::remove_dir_all(state.path.parent().unwrap());
    }

    #[test]
    fn no_more_of_a_kind_is_held_than_the_service_keeps() {
        let mut inner = Inner::default();
        let upload = alert(1, NOW, AlertKind::UnusualUpload, r"c:\up.exe");
        let new = (2..=MAX_HELD as i64 + 4).map(|id| alert(id, NOW, AlertKind::NewApp, "a"));
        let all: Vec<Alert> = std::iter::once(upload).chain(new).collect();
        let latest = all.last().unwrap().id;
        inner.take(page(all, latest), NOW);
        assert_eq!(inner.cache.len(), MAX_HELD + 1);
        assert_eq!((inner.cache[0].id, inner.cache[1].id), (1, 5));
    }

    #[test]
    fn notifications_say_what_happened() {
        let upload = alert(1, NOW, AlertKind::UnusualUpload, r"c:\a.exe");
        assert_eq!(words(&upload, false).1, "A uploaded 250 MB in 10 minutes.");
        let new = alert(1, NOW, AlertKind::NewApp, r"c:\a.exe");
        assert_eq!(words(&new, false).0, "New app online");
        assert!(words(&new, true).1.contains("blocked it"));
        assert_eq!(grouped(0), "Open Sluice to see them.");
        assert!(grouped(2).starts_with("2 new programs were blocked."));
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
        // Two versions of one program are one, and their traffic adds up.
        let used = |path: &str, name: &str, down| HistoryApp {
            down,
            ..app(path, name)
        };
        reply.apps = vec![
            used(r"c:\x.exe", "X", 50),
            used(r"c:\d\app-1.0\d.exe", "Discord", 30),
            used(r"c:\d\app-1.1\d.exe", "Discord", 30),
        ];
        assert!(summary(&reply)
            .unwrap()
            .1
            .ends_with("Most used by Discord and X."));
    }

    #[test]
    fn last_week_is_seven_local_days_even_when_the_clocks_change() {
        // Clocks two hours ahead until a Sunday inside the week, then one, and
        // the other way round.
        let monday_noon = OffsetDateTime::from_unix_timestamp(1_793_016_000).unwrap();
        assert_eq!(monday_noon.weekday(), time::Weekday::Monday);
        let change = monday_noon - time::Duration::hours(35);
        for (before, after) in [(2, 1), (1, 2), (1, 1)] {
            let offset = move |at: OffsetDateTime| {
                let hours = if at < change { before } else { after };
                UtcOffset::from_hms(hours, 0, 0).unwrap()
            };
            let (monday, query) = last_week(monday_noon.unix_timestamp(), offset);
            assert_eq!(monday, monday_noon.date().to_julian_day());
            assert_eq!(query.end - query.start, 7 * 86_400);
            assert_eq!(query.utc_offset_secs, i64::from(before) * 3600);
            assert_eq!((query.start + query.utc_offset_secs) % 86_400, 0);
            assert_eq!(query.filter.scope, Some(Scope::Internet));
        }
    }
}
