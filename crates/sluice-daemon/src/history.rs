//! Usage history: the per-minute buffer the tick loop fills, the handle that
//! writes it to the store and answers history queries.
//!
//! One write a minute, never on the capture path; queries and writes run on
//! blocking threads so a slow disk cannot hold up a tick.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use sluice_core::{AppId, AppInfo, Direction};
use sluice_ipc::{
    Alert, AlertKind, AlertsReply, ByteTotals, HistoryApp, HistoryBucket, HistoryQuery,
    HistoryReply, RecentReply, ScopeTotals, TrafficHost, TrafficKind, TrafficQuery, TrafficReply,
    TrafficStream,
};
use sluice_store::{Query, Store, TrafficFilter, TrafficRow, UsageRow};

use crate::alerts::Watch;
use crate::datadir;
use crate::rates::RateRing;
use crate::recent::RecentRing;
use crate::traffic::{ClosedTraffic, TrafficBuffer};

/// Old rows are pruned when the hour changes, and once at start.
const PRUNE_EVERY_MINUTES: i64 = 60;

/// Bytes one app moved in the open minute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppBytes {
    pub app: AppId,
    pub name: String,
    pub up: u64,
    pub down: u64,
}

/// A finished minute, ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    /// UTC minute number (unix seconds / 60).
    pub minute: i64,
    pub apps: Vec<AppBytes>,
}

/// Per-app bytes of the minute in progress.
#[derive(Default)]
pub struct UsageBuffer {
    minute: Option<i64>,
    apps: HashMap<AppId, (String, u64, u64)>,
}

impl UsageBuffer {
    /// Move to `minute`. If it is a later minute than the open one, the open
    /// one is closed and returned (when it saw any traffic). Call before
    /// recording a tick's bytes.
    pub fn advance(&mut self, minute: i64) -> Option<Closed> {
        match self.minute {
            Some(open) if minute <= open => None,
            Some(_) => {
                let closed = self.take();
                self.minute = Some(minute);
                closed
            }
            None => {
                self.minute = Some(minute);
                None
            }
        }
    }

    /// Add bytes to the open minute.
    pub fn record(&mut self, info: &AppInfo, direction: Direction, bytes: u64) {
        let entry = self
            .apps
            .entry(info.app.clone())
            .or_insert_with(|| (info.name.clone(), 0, 0));
        entry.0.clone_from(&info.name);
        let slot = match direction {
            Direction::Up => &mut entry.1,
            Direction::Down => &mut entry.2,
        };
        *slot = slot.saturating_add(bytes);
    }

    /// What the open minute holds so far, without closing it.
    pub fn peek(&self) -> Option<Closed> {
        let minute = self.minute?;
        if self.apps.is_empty() {
            return None;
        }
        let apps = self
            .apps
            .iter()
            .map(|(app, (name, up, down))| AppBytes {
                app: app.clone(),
                name: name.clone(),
                up: *up,
                down: *down,
            })
            .collect();
        Some(Closed { minute, apps })
    }

    /// Close the open minute now (shutdown), returning what it holds.
    pub fn take(&mut self) -> Option<Closed> {
        let minute = self.minute?;
        if self.apps.is_empty() {
            return None;
        }
        let apps = self
            .apps
            .drain()
            .map(|(app, (name, up, down))| AppBytes {
                app,
                name,
                up,
                down,
            })
            .collect();
        Some(Closed { minute, apps })
    }
}

/// The minute in progress: what the tick loop is filling, and what a query
/// reads so the newest seconds show up before the minute is stored.
#[derive(Default)]
pub struct Recorder {
    pub usage: UsageBuffer,
    pub traffic: TrafficBuffer,
    pub recent: RecentRing,
    pub rates: RateRing,
}

/// The history database, shared between the tick loop (writes) and the
/// clients (queries).
#[derive(Clone)]
pub struct History {
    store: Arc<Mutex<Store>>,
    recorder: Arc<Mutex<Recorder>>,
    watch: Arc<Mutex<Watch>>,
}

impl History {
    /// Open (or create) the database in the data folder.
    pub fn open_default() -> anyhow::Result<Self> {
        let dir = datadir::data_dir();
        // No history rather than history in a folder others may control: if
        // the standard folder cannot be locked down, the daemon runs without.
        datadir::prepare(&dir, datadir::is_default())
            .with_context(|| format!("could not set up {}", dir.display()))?;
        let path = dir.join("history.db");
        let store =
            Store::open(&path).with_context(|| format!("could not open {}", path.display()))?;
        tracing::info!(path = %path.display(), "history database ready");
        let history = Self::from_store(store);
        history.prune_now();
        history.restore_recent();
        Ok(history)
    }

    pub(crate) fn from_store(store: Store) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            recorder: Arc::new(Mutex::new(Recorder::default())),
            watch: Arc::default(),
        }
    }

    /// The minute in progress. Hold it briefly and never across an await:
    /// the tick loop and the queries both take it.
    pub fn recorder(&self) -> MutexGuard<'_, Recorder> {
        self.recorder.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_store(Store::open_in_memory().expect("in-memory store"))
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        // A panic mid-write leaves SQLite consistent; keep serving.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Run `f` on the database, which the writes and queries share. Call it
    /// from a blocking thread, never from the tick.
    pub(crate) fn with_store<T>(&self, f: impl FnOnce(&Store) -> T) -> T {
        f(&self.lock())
    }

    #[cfg(test)]
    pub(crate) fn with_store_mut<T>(&self, f: impl FnOnce(&mut Store) -> T) -> T {
        f(&mut self.lock())
    }

    fn prune_now(&self) {
        let now = unix_secs();
        if let Err(e) = self.lock().prune(now, local_offset_secs()) {
            tracing::warn!(error = %e, "could not prune old history");
        }
    }

    /// Store a closed minute, and prune on the hour. Errors are logged: a
    /// failed write must never stop the daemon.
    pub async fn write(&self, closed: Closed) {
        let history = self.clone();
        let result = tokio::task::spawn_blocking(move || history.write_blocking(&closed)).await;
        if let Err(e) = result {
            tracing::warn!(error = %e, "history write did not finish");
        }
    }

    fn write_blocking(&self, closed: &Closed) {
        let unix_secs = closed.minute * 60;
        let offset = local_offset_secs();
        let rows: Vec<UsageRow<'_>> = closed
            .apps
            .iter()
            .map(|a| UsageRow {
                path: &a.app.0,
                name: &a.name,
                up: a.up,
                down: a.down,
            })
            .collect();
        let mut store = self.lock();
        if let Err(e) = store.add_usage_batch(unix_secs, offset, &rows) {
            tracing::warn!(error = %e, "could not write history");
        }
        if closed.minute % PRUNE_EVERY_MINUTES == 0 {
            if let Err(e) = store.prune(unix_secs, offset) {
                tracing::warn!(error = %e, "could not prune old history");
            }
        }
    }

    /// Store a closed minute of traffic detail. Errors are logged, like
    /// [`History::write`].
    pub async fn write_traffic(&self, closed: ClosedTraffic) {
        let history = self.clone();
        let result =
            tokio::task::spawn_blocking(move || history.write_traffic_blocking(&closed)).await;
        if let Err(e) = result {
            tracing::warn!(error = %e, "traffic write did not finish");
        }
    }

    fn write_traffic_blocking(&self, closed: &ClosedTraffic) {
        let rows: Vec<TrafficRow<'_>> = closed
            .rows
            .iter()
            .map(|r| TrafficRow {
                app: &r.app.0,
                app_name: &r.name,
                host: &r.host,
                ip: r.ip,
                kind: r.kind,
                scope: r.scope,
                up: r.up,
                down: r.down,
            })
            .collect();
        let mut store = self.lock();
        if let Err(e) = store.add_traffic_batch(closed.minute * 60, local_offset_secs(), &rows) {
            tracing::warn!(error = %e, "could not write traffic detail");
            return;
        }
        let mut watch = self.watch.lock().unwrap_or_else(|e| e.into_inner());
        watch.look(&store, closed, unix_secs());
    }

    /// Load the live chart's saved buckets, so a restart does not empty it.
    /// Run once at start, before the first tick. A bad read is only logged.
    fn restore_recent(&self) {
        let saved = match self.lock().load_recent() {
            Ok(saved) => saved,
            Err(e) => {
                tracing::warn!(error = %e, "could not read the saved live chart");
                return;
            }
        };
        if let Some(saved) = saved {
            self.recorder().recent.restore(&saved, now_ms());
        }
    }

    /// Save the live chart's buckets. Errors are logged, like
    /// [`History::write`].
    pub async fn save_recent(&self) {
        let history = self.clone();
        let result = tokio::task::spawn_blocking(move || history.save_recent_blocking()).await;
        if let Err(e) = result {
            tracing::warn!(error = %e, "live chart save did not finish");
        }
    }

    fn save_recent_blocking(&self) {
        // Copy under the recorder lock, write after it is released: the tick
        // loop takes that lock every second.
        let Some(saved) = self.recorder().recent.save(now_ms()) else {
            return;
        };
        if let Err(e) = self.lock().save_recent(&saved) {
            tracing::warn!(error = %e, "could not save the live chart");
        }
    }

    /// The last few minutes of total traffic in five-second buckets, and each
    /// app's rates if asked for. Served from memory, so it never waits for
    /// the database.
    pub fn recent_reply(&self, rates: bool) -> RecentReply {
        let now_ms = unix_secs().saturating_mul(1000);
        let recorder = self.recorder();
        let mut reply = recorder.recent.reply(u64::try_from(now_ms).unwrap_or(0));
        reply.rates = rates.then(|| recorder.rates.reply());
        reply
    }

    /// Read the watched system settings and raise alerts for what is new.
    /// `last` is what was read and stored before, and when: nothing is written
    /// for a look that has not changed, but once a day.
    pub fn watch_settings(&self, last: &mut Option<(i64, Vec<crate::sysconf::Look>)>) {
        let looks = crate::sysconf::read();
        let now = unix_secs();
        if matches!(last, Some((at, before)) if *before == looks && now - *at < 86_400) {
            return;
        }
        let mut stored = true;
        for look in &looks {
            // Locked for one at a time, so that traffic is not kept waiting.
            let done = self
                .lock()
                .note_setting(look.kind, &look.scope, &look.values, now);
            if let Err(e) = done {
                tracing::warn!(error = %e, "could not note a system setting");
                stored = false;
            }
        }
        *last = stored.then_some((now, looks));
    }

    /// Read who else is on the private networks and raise alerts for
    /// strangers.
    pub fn watch_devices(&self) {
        let own = match self.lock().own_networks() {
            Ok(own) => own,
            Err(e) => {
                tracing::warn!(error = %e, "could not read which networks are the user's own");
                return;
            }
        };
        for (network, devices) in crate::sysconf::devices(&own) {
            let done = self.lock().note_devices(&network, &devices, unix_secs());
            if let Err(e) = done {
                tracing::warn!(error = %e, "could not note the devices on a network");
            }
        }
    }

    /// The alerts numbered above `after`, or why they cannot be read.
    pub async fn alerts(&self, after: i64) -> Result<AlertsReply, &'static str> {
        let history = self.clone();
        let result = tokio::task::spawn_blocking(move || history.lock().alerts_after(after)).await;
        match result {
            Ok(Ok((alerts, latest))) => Ok(AlertsReply {
                alerts: alerts
                    .into_iter()
                    .map(|a| Alert {
                        id: a.id,
                        at: a.at,
                        kind: match a.kind {
                            sluice_store::AlertKind::NewApp => AlertKind::NewApp,
                            sluice_store::AlertKind::UnusualUpload => AlertKind::UnusualUpload,
                            sluice_store::AlertKind::DnsChanged => AlertKind::DnsChanged,
                            sluice_store::AlertKind::ProxyChanged => AlertKind::ProxyChanged,
                            sluice_store::AlertKind::HostsChanged => AlertKind::HostsChanged,
                            sluice_store::AlertKind::NewDevice => AlertKind::NewDevice,
                        },
                        app: a.app,
                        name: a.name,
                        bytes: a.bytes,
                    })
                    .collect(),
                latest,
            }),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "could not read alerts");
                Err("could not read alerts")
            }
            Err(e) => {
                tracing::warn!(error = %e, "alert query did not finish");
                Err("could not read alerts")
            }
        }
    }

    /// Answer a traffic query, or say why not. Errors carry no internals.
    pub async fn traffic_query(&self, query: TrafficQuery) -> Result<TrafficReply, &'static str> {
        let history = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let q = sluice_store::TrafficQuery {
                start: query.start,
                end: query.end,
                bucket_secs: query.bucket_secs,
                utc_offset_secs: query.utc_offset_secs,
                now_secs: unix_secs(),
                filter: TrafficFilter {
                    apps: query.filter.apps,
                    hosts: query.filter.hosts,
                    kinds: query.filter.kinds,
                    scope: query.filter.scope.map(|s| match s {
                        sluice_ipc::Scope::Internet => sluice_store::Scope::Internet,
                        sluice_ipc::Scope::Local => sluice_store::Scope::Local,
                    }),
                },
            };
            // The minute in progress, copied out so the recorder is free again
            // before the database is touched.
            let open = {
                let rec = history.recorder();
                let usage = rec.usage.peek();
                rec.traffic.peek(usage.as_ref())
            };
            let mut store = history.lock();
            match open {
                Some(open) => {
                    let rows: Vec<TrafficRow<'_>> = open
                        .rows
                        .iter()
                        .map(|r| TrafficRow {
                            app: &r.app.0,
                            app_name: &r.name,
                            host: &r.host,
                            ip: r.ip,
                            kind: r.kind,
                            scope: r.scope,
                            up: r.up,
                            down: r.down,
                        })
                        .collect();
                    store.query_traffic_with_open(
                        &q,
                        &sluice_store::OpenMinute {
                            unix_secs: open.minute * 60,
                            utc_offset_secs: local_offset_secs(),
                            rows: &rows,
                        },
                    )
                }
                None => store.query_traffic(&q),
            }
        })
        .await;
        match result {
            Ok(Ok(usage)) => Ok(traffic_reply(usage)),
            Ok(Err(sluice_store::Error::BadQuery(_))) => Err("bad traffic query"),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "traffic query failed");
                Err("history unavailable")
            }
            Err(e) => {
                tracing::warn!(error = %e, "traffic query did not finish");
                Err("history unavailable")
            }
        }
    }

    /// Answer a client's query, or say why not. The error text goes to the
    /// client, so it never carries paths or internals.
    pub async fn query(&self, query: HistoryQuery) -> Result<HistoryReply, &'static str> {
        let history = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let q = Query {
                start: query.start,
                end: query.end,
                bucket_secs: query.bucket_secs,
                utc_offset_secs: query.utc_offset_secs,
                app: query.app.as_ref().map(|a| a.0.as_str()),
            };
            history.lock().query(&q)
        })
        .await;
        match result {
            Ok(Ok(usage)) => Ok(reply(usage)),
            Ok(Err(sluice_store::Error::BadQuery(_))) => Err("bad history query"),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "history query failed");
                Err("history unavailable")
            }
            Err(e) => {
                tracing::warn!(error = %e, "history query did not finish");
                Err("history unavailable")
            }
        }
    }
}

fn traffic_reply(usage: sluice_store::TrafficUsage) -> TrafficReply {
    let totals = |t: sluice_store::Totals| ByteTotals {
        up: t.up,
        down: t.down,
    };
    TrafficReply {
        bucket_secs: usage.bucket_secs,
        buckets: usage
            .buckets
            .into_iter()
            .map(|b| HistoryBucket {
                start: b.start,
                up: b.up,
                down: b.down,
            })
            .collect(),
        apps: usage
            .apps
            .into_iter()
            .map(|a| HistoryApp {
                app: a.path,
                name: a.name,
                up: a.up,
                down: a.down,
            })
            .collect(),
        hosts: usage
            .hosts
            .into_iter()
            .map(|h| TrafficHost {
                host: h.name,
                ip: h.ip,
                scope: match h.scope {
                    sluice_store::Scope::Internet => Some(sluice_ipc::Scope::Internet),
                    sluice_store::Scope::Local => Some(sluice_ipc::Scope::Local),
                    sluice_store::Scope::Unclassified => None,
                },
                top_app: h.top_app,
                top_app_name: h.top_app_name,
                up: h.up,
                down: h.down,
            })
            .collect(),
        kinds: usage
            .kinds
            .into_iter()
            .map(|k| TrafficKind {
                kind: k.name,
                up: k.up,
                down: k.down,
            })
            .collect(),
        scopes: ScopeTotals {
            internet: totals(usage.scopes.internet),
            local: totals(usage.scopes.local),
            unclassified: totals(usage.scopes.unclassified),
        },
        streams: usage
            .streams
            .into_iter()
            .map(|s| TrafficStream {
                app: s.path,
                name: s.name,
                up: s.up,
                down: s.down,
            })
            .collect(),
    }
}

fn reply(usage: sluice_store::Usage) -> HistoryReply {
    HistoryReply {
        buckets: usage
            .buckets
            .into_iter()
            .map(|b| HistoryBucket {
                start: b.start,
                up: b.up,
                down: b.down,
            })
            .collect(),
        apps: usage
            .apps
            .into_iter()
            .map(|a| HistoryApp {
                app: a.path,
                name: a.name,
                up: a.up,
                down: a.down,
            })
            .collect(),
    }
}

fn now_ms() -> u64 {
    u64::try_from(unix_secs()).unwrap_or(0).saturating_mul(1000)
}

pub fn unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Local time minus UTC, in seconds, right now (daylight saving included).
#[cfg(windows)]
pub fn local_offset_secs() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

    /// `TIME_ZONE_ID_STANDARD` and `TIME_ZONE_ID_DAYLIGHT`.
    const STANDARD: u32 = 1;
    const DAYLIGHT: u32 = 2;

    // SAFETY: TIME_ZONE_INFORMATION is plain data; all zeros is a valid value.
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `tz` is a valid, writable TIME_ZONE_INFORMATION.
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let extra = match id {
        STANDARD => tz.StandardBias,
        DAYLIGHT => tz.DaylightBias,
        _ => 0,
    };
    // `Bias` is minutes to add to local time to get UTC.
    -i64::from(tz.Bias + extra) * 60
}

#[cfg(unix)]
pub fn local_offset_secs() -> i64 {
    crate::localtime::now().tm_gmtoff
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

    fn sorted(mut closed: Closed) -> Closed {
        closed.apps.sort_by(|a, b| a.app.cmp(&b.app));
        closed
    }

    #[tokio::test]
    async fn the_live_chart_survives_a_restart() {
        let before = History::in_memory();
        let now = now_ms();
        {
            let mut rec = before.recorder();
            rec.recent.advance(now);
            rec.recent.record(now, Direction::Down, 42);
        }
        before.save_recent().await;

        // A restarted service: the same database, nothing in memory.
        let after = History {
            store: before.store.clone(),
            recorder: Arc::default(),
            watch: Arc::default(),
        };
        after.restore_recent();

        let reply = after.recent_reply(false);
        assert_eq!(reply.buckets.iter().map(|b| b.down).sum::<i64>(), 42);
    }

    #[test]
    fn a_minute_closes_when_the_next_one_starts() {
        let mut buf = UsageBuffer::default();
        assert_eq!(buf.advance(10), None);
        buf.record(&info("a.exe", "A"), Direction::Up, 5);
        buf.record(&info("a.exe", "A"), Direction::Up, 7);
        buf.record(&info("a.exe", "A"), Direction::Down, 100);
        buf.record(&info("b.exe", "B"), Direction::Down, 1);

        assert_eq!(buf.advance(10), None); // same minute
        let closed = sorted(buf.advance(11).unwrap());

        assert_eq!(closed.minute, 10);
        assert_eq!(
            closed.apps,
            vec![
                AppBytes {
                    app: AppId("a.exe".into()),
                    name: "A".into(),
                    up: 12,
                    down: 100
                },
                AppBytes {
                    app: AppId("b.exe".into()),
                    name: "B".into(),
                    up: 0,
                    down: 1
                },
            ]
        );
        // The new minute starts empty.
        assert_eq!(buf.take(), None);
    }

    #[test]
    fn a_quiet_minute_closes_to_nothing() {
        let mut buf = UsageBuffer::default();
        buf.advance(1);
        assert_eq!(buf.advance(2), None);
    }

    #[test]
    fn a_clock_that_steps_back_keeps_the_open_minute() {
        let mut buf = UsageBuffer::default();
        buf.advance(50);
        buf.record(&info("a.exe", "A"), Direction::Down, 1);
        assert_eq!(buf.advance(40), None);
        assert_eq!(buf.take().unwrap().minute, 50);
    }

    #[test]
    fn byte_counts_saturate() {
        let mut buf = UsageBuffer::default();
        buf.advance(1);
        buf.record(&info("a.exe", "A"), Direction::Up, u64::MAX);
        buf.record(&info("a.exe", "A"), Direction::Up, 5);
        assert_eq!(buf.take().unwrap().apps[0].up, u64::MAX);
    }

    #[test]
    fn the_latest_name_wins() {
        let mut buf = UsageBuffer::default();
        buf.advance(1);
        buf.record(&info("a.exe", "Old"), Direction::Up, 1);
        buf.record(&info("a.exe", "New"), Direction::Up, 1);
        assert_eq!(buf.take().unwrap().apps[0].name, "New");
    }

    #[tokio::test]
    async fn written_minutes_can_be_queried() {
        let history = History::in_memory();
        let minute = 1_000_000;
        history
            .write(Closed {
                minute,
                apps: vec![AppBytes {
                    app: AppId("a.exe".into()),
                    name: "A".into(),
                    up: 3,
                    down: 30,
                }],
            })
            .await;

        let reply = history
            .query(HistoryQuery {
                start: minute * 60,
                end: minute * 60 + 120,
                bucket_secs: 60,
                utc_offset_secs: 0,
                app: None,
            })
            .await
            .unwrap();

        assert_eq!(reply.buckets.len(), 2);
        assert_eq!((reply.buckets[0].up, reply.buckets[0].down), (3, 30));
        assert_eq!(reply.apps[0].name, "A");
    }

    #[tokio::test]
    async fn written_traffic_can_be_queried() {
        use crate::traffic::TrafficEntry;
        let history = History::in_memory();
        // Within the last day, so the minute tier answers.
        let minute = unix_secs() / 60 - 30;
        history
            .write_traffic(ClosedTraffic {
                minute,
                rows: vec![TrafficEntry {
                    app: AppId("a.exe".into()),
                    name: "A".into(),
                    host: "cdn.example.com".into(),
                    ip: Some("203.0.113.9".parse().unwrap()),
                    kind: "HTTPS",
                    scope: sluice_store::Scope::Internet,
                    up: 3,
                    down: 30,
                }],
            })
            .await;

        let reply = history
            .traffic_query(TrafficQuery {
                start: minute * 60,
                end: minute * 60 + 120,
                bucket_secs: 60,
                utc_offset_secs: 0,
                filter: Default::default(),
            })
            .await
            .unwrap();

        assert_eq!(reply.bucket_secs, 60);
        assert_eq!((reply.buckets[0].up, reply.buckets[0].down), (3, 30));
        assert_eq!(reply.hosts[0].host, "cdn.example.com");
        assert_eq!(reply.hosts[0].top_app, "a.exe");
        assert_eq!(reply.hosts[0].ip, Some("203.0.113.9".parse().unwrap()));
        assert_eq!(reply.hosts[0].scope, Some(sluice_ipc::Scope::Internet));
        assert_eq!(reply.kinds[0].kind, "HTTPS");
        assert_eq!(reply.scopes.internet.down, 30);
    }

    #[tokio::test]
    async fn the_minute_in_progress_is_in_a_traffic_query_and_not_stored() {
        use sluice_core::{FlowKey, Protocol};
        let history = History::in_memory();
        let now = unix_secs();
        let minute = now / 60;
        let steam = info("steam.exe", "Steam");
        {
            let mut rec = history.recorder();
            rec.usage.advance(minute);
            rec.traffic.advance(minute, None);
            rec.usage.record(&steam, Direction::Down, 1_000);
            let key = FlowKey {
                pid: 7,
                protocol: Protocol::Tcp,
                local_port: 50_000,
                remote_ip: "203.0.113.9".parse().unwrap(),
                remote_port: 443,
            };
            rec.traffic.record_flow(&steam, &key, 0, 600, |_, _| None);
            let named = |_, _| Some("cdn.example.com".to_owned());
            rec.usage.record(&steam, Direction::Down, 50);
            rec.traffic.record_flow(&steam, &key, 0, 50, named);
        }
        let query = TrafficQuery {
            start: now - 300,
            end: now + 60,
            bucket_secs: 60,
            utc_offset_secs: 0,
            filter: Default::default(),
        };

        let reply = history.traffic_query(query.clone()).await.unwrap();

        // 600 bytes by flow to a host, 50 to a named one, 400 more that no
        // flow accounted for.
        let down: i64 = reply.buckets.iter().map(|b| b.down).sum();
        assert_eq!(down, 1_050);
        let named = reply.hosts.iter().find(|h| h.host == "cdn.example.com");
        assert_eq!(named.unwrap().ip, Some("203.0.113.9".parse().unwrap()));
        let nobody = reply.hosts.iter().find(|h| h.host == "(not attributed)");
        assert_eq!(nobody.unwrap().scope, None);
        let host = |name: &str| reply.hosts.iter().find(|h| h.host == name).map(|h| h.down);
        assert_eq!(host("203.0.113.9"), Some(600));
        assert_eq!(host("(not attributed)"), Some(400));
        assert_eq!(reply.scopes.unclassified.down, 400);

        // Reading did not store it, and reading again gives the same answer
        // (the buffer is not drained).
        let stored = history
            .lock()
            .query_traffic(&sluice_store::TrafficQuery {
                start: query.start,
                end: query.end,
                bucket_secs: 60,
                utc_offset_secs: 0,
                now_secs: now,
                filter: Default::default(),
            })
            .unwrap();
        assert_eq!(stored.buckets.iter().map(|b| b.down).sum::<i64>(), 0);
        assert_eq!(history.traffic_query(query).await.unwrap(), reply);
    }

    #[tokio::test]
    async fn a_bad_traffic_query_is_refused_without_detail() {
        let history = History::in_memory();
        let err = history
            .traffic_query(TrafficQuery {
                start: 10,
                end: 5,
                bucket_secs: 60,
                utc_offset_secs: 0,
                filter: Default::default(),
            })
            .await
            .unwrap_err();
        assert_eq!(err, "bad traffic query");
    }

    #[tokio::test]
    async fn a_bad_query_is_refused_without_detail() {
        let history = History::in_memory();
        let err = history
            .query(HistoryQuery {
                start: 10,
                end: 5,
                bucket_secs: 60,
                utc_offset_secs: 0,
                app: None,
            })
            .await
            .unwrap_err();
        assert_eq!(err, "bad history query");
    }

    #[cfg(windows)]
    #[test]
    fn the_local_offset_is_a_sane_time_zone() {
        let offset = local_offset_secs();
        assert!((-14 * 3_600..=14 * 3_600).contains(&offset), "{offset}");
        assert_eq!(offset % 900, 0, "{offset}");
    }
}
