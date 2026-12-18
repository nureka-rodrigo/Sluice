//! Usage history: the per-minute buffer the tick loop fills, the handle that
//! writes it to the store and answers history queries.
//!
//! One write a minute, never on the capture path; queries and writes run on
//! blocking threads so a slow disk cannot hold up a tick.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use sluice_core::{AppId, AppInfo, Direction};
use sluice_ipc::{HistoryApp, HistoryBucket, HistoryQuery, HistoryReply};
use sluice_store::{Query, Store, UsageRow};

/// The environment variable that moves the data folder (tests, portable
/// use).
pub const DATA_DIR_ENV: &str = "SLUICE_DATA_DIR";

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

/// The history database, shared between the tick loop (writes) and the
/// clients (queries).
#[derive(Clone)]
pub struct History {
    store: Arc<Mutex<Store>>,
}

impl History {
    /// Open (or create) the database in the data folder.
    pub fn open_default() -> anyhow::Result<Self> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("could not create {}", dir.display()))?;
        let path = dir.join("history.db");
        let store =
            Store::open(&path).with_context(|| format!("could not open {}", path.display()))?;
        tracing::info!(path = %path.display(), "history database ready");
        let history = Self::from_store(store);
        history.prune_now();
        Ok(history)
    }

    fn from_store(store: Store) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
        }
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_store(Store::open_in_memory().expect("in-memory store"))
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        // A panic mid-write leaves SQLite consistent; keep serving.
        self.store.lock().unwrap_or_else(|e| e.into_inner())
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

/// Where the database lives: `SLUICE_DATA_DIR`, else the machine-wide app
/// data folder.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramData")
            .filter(|d| !d.is_empty())
            .map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
        base.join("Sluice")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("/var/lib/sluice")
    }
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

#[cfg(not(windows))]
pub fn local_offset_secs() -> i64 {
    0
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
