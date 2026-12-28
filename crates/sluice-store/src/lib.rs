//! Local usage history in SQLite (WAL mode): per-minute and per-day rollups.
//!
//! Traffic detail (per app, remote host, traffic type and scope) lives in
//! the `traffic_*` tables: per minute for 24 hours, per hour for 31 days, per
//! day for two years. See the `traffic` module.
//!
//! Minutes are keyed by UTC minute number. Days are keyed by **local** date
//! number (`(unix_secs + utc_offset) / 86400`), using the offset the caller
//! gives at write time, so "since the 1st" and daily bars follow the user's
//! calendar. Schema v1 keyed days by UTC; nothing ever wrote it.

mod alerts;
mod profiles;
mod traffic;

pub use alerts::{
    program_key, Alert, AlertKind, SettingValue, ALERT_KEEP_DAYS, MAX_ALERTS, MAX_ALERT_ROWS,
    UPLOAD_HISTORY_DAYS,
};
pub use profiles::StoredProfile;

pub use traffic::{
    HostUsage, KindUsage, OpenMinute, Scope, ScopeTotals, Stream, Totals, TrafficFilter,
    TrafficQuery, TrafficRow, TrafficUsage, MAX_FILTER_BYTES, MAX_FILTER_ENTRIES, MAX_FILTER_HOSTS,
    MAX_STREAMS, OTHER_HOSTS, UNATTRIBUTED,
};

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use sluice_core::{Period, Quota, Schedule};

/// Bump when the schema changes; migrations key off `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 12;

/// Per-minute rows are kept this many days.
pub const MINUTE_RETENTION_DAYS: i64 = 31;
/// Per-day rows are kept this many days.
pub const DAY_RETENTION_DAYS: i64 = 730;

/// Most buckets one query returns.
pub const MAX_BUCKETS: i64 = 2_000;
/// Most per-app rows one query lists; the rest are folded into "Other".
pub const MAX_APP_ROWS: usize = 500;
/// Largest UTC offset accepted: UTC+14 is the real maximum, with headroom.
pub const MAX_OFFSET_SECS: i64 = 18 * 3_600;

const MINUTE: i64 = 60;
const DAY: i64 = 86_400;

/// Name of the row that folds apps past [`MAX_APP_ROWS`]. Its path is empty.
pub const OTHER_NAME: &str = "Other";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS apps (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,
    display_name TEXT
);
-- Time first: range scans and pruning walk the key in order, and new rows
-- append at the end.
CREATE TABLE IF NOT EXISTS usage_minute (
    minute  INTEGER NOT NULL, -- unix time / 60
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (minute, app_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS usage_day (
    day     INTEGER NOT NULL, -- local date number: (unix time + offset) / 86400
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (day, app_id)
) WITHOUT ROWID;
-- Schema v3: traffic detail. Names are kept once in the dictionaries.
CREATE TABLE IF NOT EXISTS hosts (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);
-- Schema v12: the last address of each named host on the internet, which
-- tells its country.
CREATE TABLE IF NOT EXISTS host_ips (
    host_id INTEGER PRIMARY KEY REFERENCES hosts(id) ON DELETE CASCADE,
    ip      TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS kinds (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS traffic_minute (
    minute  INTEGER NOT NULL, -- unix time / 60
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    host_id INTEGER NOT NULL REFERENCES hosts(id),
    kind_id INTEGER NOT NULL REFERENCES kinds(id),
    scope   INTEGER NOT NULL, -- 0 internet, 1 local network, 2 unclassified
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (minute, app_id, host_id, kind_id, scope)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS traffic_hour (
    hour    INTEGER NOT NULL, -- (unix time + minutes of the UTC offset past the hour) / 3600
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    host_id INTEGER NOT NULL REFERENCES hosts(id),
    kind_id INTEGER NOT NULL REFERENCES kinds(id),
    scope   INTEGER NOT NULL,
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (hour, app_id, host_id, kind_id, scope)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS traffic_day (
    day     INTEGER NOT NULL, -- local date number
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    host_id INTEGER NOT NULL REFERENCES hosts(id),
    kind_id INTEGER NOT NULL REFERENCES kinds(id),
    scope   INTEGER NOT NULL,
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (day, app_id, host_id, kind_id, scope)
) WITHOUT ROWID;
-- Schema v4: the live chart's last few minutes, saved so a service restart
-- does not empty it. One copy, replaced whole each time.
CREATE TABLE IF NOT EXISTS recent_bucket (
    start INTEGER PRIMARY KEY, -- unix seconds
    up    INTEGER NOT NULL,
    down  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS recent_meta (
    id    INTEGER PRIMARY KEY CHECK (id = 1),
    began INTEGER NOT NULL, -- unix seconds: when the ring began to count
    saved INTEGER NOT NULL  -- unix seconds: when this copy was written
);
-- Schema v5: per-app limits and their settings. Kept by path, not by app id,
-- so pruning old history never drops a limit.
CREATE TABLE IF NOT EXISTS limits (
    app     TEXT PRIMARY KEY,
    name    TEXT NOT NULL,
    blocked INTEGER NOT NULL,
    up_bps  INTEGER -- bytes per second, NULL for no cap
);
-- Schema v7: when a limit is in force. No row means always.
CREATE TABLE IF NOT EXISTS limit_schedules (
    app      TEXT PRIMARY KEY,
    from_min INTEGER NOT NULL,
    to_min   INTEGER NOT NULL,
    days     INTEGER NOT NULL -- bit 0 Monday
);
-- Schema v8: how much an app may use before its limit applies.
CREATE TABLE IF NOT EXISTS limit_quotas (
    app    TEXT PRIMARY KEY,
    bytes  INTEGER NOT NULL,
    period INTEGER NOT NULL -- 0 a day, 1 a month
);
-- Schema v9: programs blocked, or still to be blocked, for being new.
CREATE TABLE IF NOT EXISTS new_blocks (
    app  TEXT PRIMARY KEY,
    done INTEGER NOT NULL -- 1 once the block is saved
);
-- Schema v11: saved sets of limits, and the network each one is for.
CREATE TABLE IF NOT EXISTS profiles (
    name         TEXT PRIMARY KEY COLLATE NOCASE,
    network      TEXT,
    network_name TEXT
);
CREATE TABLE IF NOT EXISTS profile_limits (
    profile  TEXT NOT NULL COLLATE NOCASE,
    app      TEXT NOT NULL,
    name     TEXT NOT NULL,
    blocked  INTEGER NOT NULL,
    up_bps   INTEGER,
    from_min INTEGER,
    to_min   INTEGER,
    days     INTEGER,
    bytes    INTEGER,
    period   INTEGER,
    PRIMARY KEY (profile, app)
);
-- Schema v10: every value the watched system settings have held.
CREATE TABLE IF NOT EXISTS seen_settings (
    kind  INTEGER NOT NULL,
    scope TEXT NOT NULL,
    value TEXT NOT NULL,
    seen  INTEGER NOT NULL, -- last found there, to the day
    PRIMARY KEY (kind, scope, value)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
-- Schema v6: alerts, and the programs seen online (see alerts.rs).
CREATE TABLE IF NOT EXISTS alerts (
    id      INTEGER PRIMARY KEY AUTOINCREMENT, -- never used again
    at      INTEGER NOT NULL, -- unix seconds
    kind    INTEGER NOT NULL, -- 0 new app, 1 unusual upload
    app     TEXT NOT NULL,
    name    TEXT NOT NULL,
    program TEXT NOT NULL,
    bytes   INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS known_programs (
    program TEXT PRIMARY KEY,
    seen    INTEGER NOT NULL -- unix seconds, to within a day
) WITHOUT ROWID;
";

/// The `settings` key for asking for admin approval to change limits.
const LIMIT_PROMPT: &str = "limit_prompt";
/// Followed by a network's id.
const OWN_NETWORK: &str = "own_network:";
const LOCKDOWN: &str = "lockdown";
pub(crate) const BLOCK_NEW: &str = "block_new";

/// A limit as stored. `app` is the executable path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLimit {
    pub app: String,
    pub name: String,
    pub blocked: bool,
    /// Upload cap in bytes per second.
    pub up_bps: Option<u64>,
    /// When the limit is in force. `None` is always.
    pub schedule: Option<Schedule>,
    /// How much the app uses before the limit applies. `None` is nothing.
    pub quota: Option<Quota>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    TooNew { found: i64, supported: i64 },
    #[error("bad history query: {0}")]
    BadQuery(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Bytes one app moved in a stretch of time, to be added to the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageRow<'a> {
    /// The app's identity: its normalised executable path.
    pub path: &'a str,
    pub name: &'a str,
    pub up: u64,
    pub down: u64,
}

/// What to read back. Buckets are dense: every bucket from `start` on is
/// returned, empty ones as zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Query<'a> {
    /// Unix seconds. Rounded down to a minute, or to a local midnight for
    /// day buckets.
    pub start: i64,
    /// Unix seconds. The last bucket always ends at or after this.
    pub end: i64,
    /// A multiple of 60. From a day up, a multiple of 86,400: days are read
    /// then, minutes below.
    pub bucket_secs: i64,
    /// Local time minus UTC, in seconds. Used for day buckets only.
    pub utc_offset_secs: i64,
    /// Narrow the buckets (not the per-app list) to one app.
    pub app: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bucket {
    /// Unix seconds; a day bucket starts at local midnight.
    pub start: i64,
    pub up: i64,
    pub down: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUsage {
    pub path: String,
    pub name: String,
    pub up: i64,
    pub down: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Usage {
    pub buckets: Vec<Bucket>,
    /// Per-app totals over the whole range, busiest first. Without an app
    /// filter they add up to the buckets.
    pub apps: Vec<AppUsage>,
}

/// The live chart's recent buckets as saved, so a restart can pick them up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedRecent {
    /// Unix seconds: when the ring began to count. Earlier time is unknown.
    pub began: i64,
    /// Unix seconds: when this copy was written.
    pub saved: i64,
    /// (bucket start in unix seconds, up bytes, down bytes), oldest first.
    pub buckets: Vec<(i64, i64, i64)>,
}

pub struct Store {
    conn: Connection,
}

/// A limit from the columns `limits` selects, in that order.
fn limit_row(r: &rusqlite::Row) -> rusqlite::Result<StoredLimit> {
    Ok(StoredLimit {
        app: r.get(0)?,
        name: r.get(1)?,
        blocked: r.get(2)?,
        up_bps: r.get::<_, Option<i64>>(3)?.map(|v| v.max(0) as u64),
        schedule: match (r.get(4)?, r.get(5)?, r.get(6)?) {
            (Some(from), Some(to), Some(days)) => Some(Schedule { from, to, days }),
            _ => None,
        },
        quota: match (r.get::<_, Option<i64>>(7)?, r.get::<_, Option<i64>>(8)?) {
            (Some(bytes), Some(period)) => Some(Quota {
                bytes: u64::try_from(bytes).unwrap_or(0),
                period: if period == 0 {
                    Period::Day
                } else {
                    Period::Month
                },
            }),
            _ => None,
        },
    })
}

/// Write a limit and what it waits for. The caller holds a transaction.
fn write_limit(conn: &rusqlite::Connection, limit: &StoredLimit) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO limits (app, name, blocked, up_bps) VALUES (?1, ?2, ?3, ?4)",
        params![
            limit.app,
            limit.name,
            limit.blocked,
            limit.up_bps.map(clamp)
        ],
    )?;
    match limit.schedule {
        Some(s) => conn.execute(
            "INSERT OR REPLACE INTO limit_schedules (app, from_min, to_min, days)
             VALUES (?1, ?2, ?3, ?4)",
            params![limit.app, s.from, s.to, s.days],
        )?,
        None => conn.execute(
            "DELETE FROM limit_schedules WHERE app = ?1",
            params![limit.app],
        )?,
    };
    match limit.quota {
        Some(q) => conn.execute(
            "INSERT OR REPLACE INTO limit_quotas (app, bytes, period) VALUES (?1, ?2, ?3)",
            params![
                limit.app,
                clamp(q.bytes),
                i64::from(q.period == Period::Month)
            ],
        )?,
        None => conn.execute(
            "DELETE FROM limit_quotas WHERE app = ?1",
            params![limit.app],
        )?,
    };
    Ok(())
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // journal_mode returns a row, so read it instead of executing it.
        let _mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")?;

        let found: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if found > SCHEMA_VERSION {
            return Err(Error::TooNew {
                found,
                supported: SCHEMA_VERSION,
            });
        }
        conn.execute_batch(SCHEMA)?;
        let store = Self { conn };
        if found < 6 && store.start_alerts(found).is_err() {
            // Alerts are not worth losing history and limits over: forget
            // what could not be learned, quietly.
            let _ = store.quiet_for_a_day();
        }
        store
            .conn
            .execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
        Ok(store)
    }

    /// Every stored limit, ordered by path.
    pub fn limits(&self) -> Result<Vec<StoredLimit>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT app, name, blocked, up_bps, from_min, to_min, days, bytes, period
             FROM limits
             LEFT JOIN limit_schedules USING (app)
             LEFT JOIN limit_quotas USING (app)
             ORDER BY app",
        )?;
        let rows = statement.query_map([], limit_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Add a limit, or replace the one for the same path.
    pub fn put_limit(&self, limit: &StoredLimit) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        write_limit(&tx, limit)?;
        tx.commit()?;
        Ok(())
    }

    /// Drop the limit for `app`. Dropping a missing one is not an error.
    pub fn delete_limit(&self, app: &str) -> Result<()> {
        // Together: a row left without its schedule would apply all day.
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM limit_schedules WHERE app = ?1", params![app])?;
        tx.execute("DELETE FROM limit_quotas WHERE app = ?1", params![app])?;
        tx.execute("DELETE FROM limits WHERE app = ?1", params![app])?;
        tx.commit()?;
        Ok(())
    }

    /// Whether changing limits needs admin approval. On until switched off.
    pub fn limit_prompt(&self) -> Result<bool> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![LIMIT_PROMPT],
                |r| r.get(0),
            )
            .optional()?;
        Ok(value.as_deref() != Some("off"))
    }

    pub fn set_limit_prompt(&self, on: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![LIMIT_PROMPT, if on { "on" } else { "off" }],
        )?;
        Ok(())
    }

    /// The ids of the networks that the user calls their own.
    pub fn own_networks(&self) -> Result<HashSet<String>> {
        let mut read = self
            .conn
            .prepare_cached("SELECT key FROM settings WHERE substr(key, 1, length(?1)) = ?1")?;
        let keys = read.query_map(params![OWN_NETWORK], |r| r.get::<_, String>(0))?;
        keys.map(|key| Ok(key?[OWN_NETWORK.len()..].to_owned()))
            .collect()
    }

    pub fn set_own_network(&self, id: &str, own: bool) -> Result<()> {
        let key = format!("{OWN_NETWORK}{id}");
        if own {
            self.conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, 'on')",
                params![key],
            )?;
        } else {
            self.conn
                .execute("DELETE FROM settings WHERE key = ?1", params![key])?;
        }
        Ok(())
    }

    /// Whether the user has cut everything off.
    pub fn lockdown(&self) -> Result<bool> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![LOCKDOWN],
                |r| r.get(0),
            )
            .optional()?;
        Ok(value.as_deref() == Some("on"))
    }

    pub fn set_lockdown(&self, on: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![LOCKDOWN, if on { "on" } else { "off" }],
        )?;
        Ok(())
    }

    /// Whether programs are blocked when they first go online.
    pub fn block_new(&self) -> Result<bool> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![BLOCK_NEW],
                |r| r.get(0),
            )
            .optional()?;
        Ok(value.as_deref() == Some("on"))
    }

    pub fn set_block_new(&self, on: bool) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![BLOCK_NEW, if on { "on" } else { "off" }],
        )?;
        if !on {
            self.conn
                .execute("DELETE FROM new_blocks WHERE done = 0", [])?;
        }
        Ok(())
    }

    /// The display name history holds for `path`, if any.
    pub fn app_name(&self, path: &str) -> Result<Option<String>> {
        let name: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT display_name FROM apps WHERE path = ?1",
                params![path],
                |r| r.get(0),
            )
            .optional()?;
        Ok(name.flatten())
    }

    /// Id for an app path, creating the row on first sight.
    pub fn app_id(&self, path: &str) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO apps (path) VALUES (?1) ON CONFLICT(path) DO NOTHING",
            params![path],
        )?;
        Ok(self
            .conn
            .query_row("SELECT id FROM apps WHERE path = ?1", params![path], |r| {
                r.get(0)
            })?)
    }

    /// Add bytes to an app's minute bucket and its (local) day bucket.
    pub fn add_usage(
        &self,
        app_id: i64,
        unix_secs: i64,
        utc_offset_secs: i64,
        up: u64,
        down: u64,
    ) -> Result<()> {
        add_usage(&self.conn, app_id, unix_secs, utc_offset_secs, up, down)
    }

    /// Add one stretch of usage for many apps in a single transaction.
    /// Rows that moved nothing are skipped.
    pub fn add_usage_batch(
        &mut self,
        unix_secs: i64,
        utc_offset_secs: i64,
        rows: &[UsageRow<'_>],
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for row in rows.iter().filter(|r| r.up > 0 || r.down > 0) {
            let id = named_app_id(&tx, row.path, row.name)?;
            add_usage(&tx, id, unix_secs, utc_offset_secs, row.up, row.down)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Replace the saved live-chart buckets with `buckets` (start, up, down).
    /// One transaction: a crash mid-save leaves the previous copy.
    pub fn save_recent(&mut self, saved: &SavedRecent) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM recent_bucket", [])?;
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO recent_bucket (start, up, down) VALUES (?1, ?2, ?3)",
            )?;
            for &(start, up, down) in &saved.buckets {
                insert.execute(params![start, up, down])?;
            }
        }
        tx.execute(
            "INSERT INTO recent_meta (id, began, saved) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET began = excluded.began, saved = excluded.saved",
            params![saved.began, saved.saved],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The saved live-chart buckets, oldest first. `None` when nothing was saved.
    pub fn load_recent(&self) -> Result<Option<SavedRecent>> {
        let meta: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT began, saved FROM recent_meta WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((began, saved)) = meta else {
            return Ok(None);
        };
        let mut stmt = self
            .conn
            .prepare("SELECT start, up, down FROM recent_bucket ORDER BY start")?;
        let buckets = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Some(SavedRecent {
            began,
            saved,
            buckets,
        }))
    }

    /// (up, down) bytes for one app on one local day.
    pub fn day_total(
        &self,
        app_id: i64,
        unix_secs: i64,
        utc_offset_secs: i64,
    ) -> Result<(i64, i64)> {
        let day = (unix_secs + utc_offset_secs).div_euclid(DAY);
        let row = self.conn.query_row(
            "SELECT COALESCE(SUM(up), 0), COALESCE(SUM(down), 0)
             FROM usage_day WHERE app_id = ?1 AND day = ?2",
            params![app_id, day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(row)
    }

    /// Read usage back as dense buckets plus per-app totals.
    pub fn query(&self, q: &Query<'_>) -> Result<Usage> {
        let plan = Plan::new(q)?;
        let app = match q.app {
            None => None,
            Some(path) => match self
                .conn
                .query_row("SELECT id FROM apps WHERE path = ?1", params![path], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
            {
                Some(id) => Some(id),
                // An app never seen has no usage: all zeros.
                None => {
                    return Ok(Usage {
                        buckets: plan.buckets(&[]),
                        apps: self.app_totals(&plan)?,
                    })
                }
            },
        };

        let sql = format!(
            "SELECT ({key} - ?1) / ?2, SUM(up), SUM(down) FROM {table}
             WHERE {key} >= ?1 AND {key} < ?3 AND (?4 IS NULL OR app_id = ?4)
             GROUP BY 1",
            key = plan.key,
            table = plan.table,
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let sums = stmt
            .query_map(params![plan.lo, plan.step, plan.hi, app], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Usage {
            buckets: plan.buckets(&sums),
            apps: self.app_totals(&plan)?,
        })
    }

    /// Per-app totals over the plan's range, busiest first, with everything
    /// past [`MAX_APP_ROWS`] folded into one "Other" row.
    fn app_totals(&self, plan: &Plan) -> Result<Vec<AppUsage>> {
        let sql = format!(
            "SELECT a.path, COALESCE(a.display_name, a.path), SUM(u.up), SUM(u.down)
             FROM {table} u JOIN apps a ON a.id = u.app_id
             WHERE u.{key} >= ?1 AND u.{key} < ?2
             GROUP BY u.app_id
             ORDER BY SUM(u.up) + SUM(u.down) DESC, a.path",
            key = plan.key,
            table = plan.table,
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut apps = stmt
            .query_map(params![plan.lo, plan.hi], |r| {
                Ok(AppUsage {
                    path: r.get(0)?,
                    name: r.get(1)?,
                    up: r.get(2)?,
                    down: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if apps.len() > MAX_APP_ROWS {
            let rest = apps.split_off(MAX_APP_ROWS);
            apps.push(AppUsage {
                path: String::new(),
                name: OTHER_NAME.to_owned(),
                up: rest.iter().map(|a| a.up).sum(),
                down: rest.iter().map(|a| a.down).sum(),
            });
        }
        Ok(apps)
    }

    /// Delete rows past retention, and apps, hosts and traffic types nothing
    /// refers to any more.
    pub fn prune(&self, now_secs: i64, utc_offset_secs: i64) -> Result<()> {
        let minute_cutoff = (now_secs - MINUTE_RETENTION_DAYS * DAY).div_euclid(MINUTE);
        let day_cutoff = (now_secs + utc_offset_secs).div_euclid(DAY) - DAY_RETENTION_DAYS;
        self.conn.execute(
            "DELETE FROM usage_minute WHERE minute < ?1",
            params![minute_cutoff],
        )?;
        self.conn
            .execute("DELETE FROM usage_day WHERE day < ?1", params![day_cutoff])?;
        self.prune_traffic(now_secs, day_cutoff)?;
        self.prune_alerts(now_secs)?;
        self.conn.execute(
            "DELETE FROM apps WHERE id NOT IN (SELECT app_id FROM usage_minute)
                                AND id NOT IN (SELECT app_id FROM usage_day)
                                AND id NOT IN (SELECT app_id FROM traffic_minute)
                                AND id NOT IN (SELECT app_id FROM traffic_hour)
                                AND id NOT IN (SELECT app_id FROM traffic_day)",
            [],
        )?;
        Ok(())
    }
}

/// A validated query turned into table, key range and bucket geometry.
struct Plan {
    table: &'static str,
    key: &'static str,
    /// Key range `[lo, hi)`, in minutes or local days.
    lo: i64,
    hi: i64,
    /// Key units per bucket.
    step: i64,
    /// Bucket count.
    n: i64,
    /// Start of bucket `i`, in unix seconds: `origin + i * span`, except
    /// that day buckets follow local midnights (`local_offset` is then set).
    origin: i64,
    span: i64,
    /// Set for day buckets: the UTC offset their midnights follow.
    local_offset: Option<i64>,
}

impl Plan {
    fn new(q: &Query<'_>) -> Result<Self> {
        if q.end <= q.start {
            return Err(Error::BadQuery("end is not after start"));
        }
        if q.bucket_secs < MINUTE || q.bucket_secs % MINUTE != 0 {
            return Err(Error::BadQuery("bucket is not a whole number of minutes"));
        }
        if q.utc_offset_secs.abs() > MAX_OFFSET_SECS {
            return Err(Error::BadQuery("UTC offset out of range"));
        }
        let (lo, step, origin, table, key, local_offset) = if q.bucket_secs >= DAY {
            if q.bucket_secs % DAY != 0 {
                return Err(Error::BadQuery("bucket is not a whole number of days"));
            }
            let d0 = (q.start + q.utc_offset_secs).div_euclid(DAY);
            (
                d0,
                q.bucket_secs / DAY,
                d0 * DAY - q.utc_offset_secs,
                "usage_day",
                "day",
                Some(q.utc_offset_secs),
            )
        } else {
            let m0 = q.start.div_euclid(MINUTE);
            (
                m0,
                q.bucket_secs / MINUTE,
                m0 * MINUTE,
                "usage_minute",
                "minute",
                None,
            )
        };
        let n = (q.end - origin + q.bucket_secs - 1) / q.bucket_secs;
        if n > MAX_BUCKETS {
            return Err(Error::BadQuery("too many buckets"));
        }
        Ok(Self {
            table,
            key,
            lo,
            hi: lo + n * step,
            step,
            n,
            origin,
            span: q.bucket_secs,
            local_offset,
        })
    }

    /// Dense buckets from sparse `(index, up, down)` sums.
    fn buckets(&self, sums: &[(i64, i64, i64)]) -> Vec<Bucket> {
        let mut out: Vec<Bucket> = (0..self.n)
            .map(|i| Bucket {
                start: self.bucket_start(i),
                up: 0,
                down: 0,
            })
            .collect();
        for &(i, up, down) in sums {
            if let Some(b) = usize::try_from(i).ok().and_then(|i| out.get_mut(i)) {
                b.up = up;
                b.down = down;
            }
        }
        out
    }

    fn bucket_start(&self, i: i64) -> i64 {
        match self.local_offset {
            // Local midnight of the bucket's first day.
            Some(offset) => (self.lo + i * self.step) * DAY - offset,
            None => self.origin + i * self.span,
        }
    }
}

/// Id for an app path, creating the row on first sight and keeping its
/// display name current.
fn named_app_id(conn: &Connection, path: &str, name: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO apps (path, display_name) VALUES (?1, ?2)
         ON CONFLICT(path) DO UPDATE SET display_name = excluded.display_name",
        params![path, name],
    )?;
    Ok(
        conn.query_row("SELECT id FROM apps WHERE path = ?1", params![path], |r| {
            r.get(0)
        })?,
    )
}

fn add_usage(
    conn: &Connection,
    app_id: i64,
    unix_secs: i64,
    utc_offset_secs: i64,
    up: u64,
    down: u64,
) -> Result<()> {
    let (up, down) = (clamp(up), clamp(down));
    let minute = unix_secs.div_euclid(MINUTE);
    let day = (unix_secs + utc_offset_secs).div_euclid(DAY);
    conn.execute(
        "INSERT INTO usage_minute (minute, app_id, up, down) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(minute, app_id) DO UPDATE SET up = up + ?3, down = down + ?4",
        params![minute, app_id, up, down],
    )?;
    conn.execute(
        "INSERT INTO usage_day (day, app_id, up, down) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(day, app_id) DO UPDATE SET up = up + ?3, down = down + ?4",
        params![day, app_id, up, down],
    )?;
    Ok(())
}

/// SQLite integers are i64; byte counts that large are not realistic.
fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Monday, 00:00 UTC.
    const T0: i64 = 20_000 * DAY;

    fn row<'a>(path: &'a str, name: &'a str, up: u64, down: u64) -> UsageRow<'a> {
        UsageRow {
            path,
            name,
            up,
            down,
        }
    }

    fn q(start: i64, end: i64, bucket_secs: i64) -> Query<'static> {
        Query {
            start,
            end,
            bucket_secs,
            utc_offset_secs: 0,
            app: None,
        }
    }

    #[test]
    fn app_id_is_stable_for_the_same_path() {
        let store = Store::open_in_memory().unwrap();
        let a = store.app_id(r"C:\Games\game.exe").unwrap();
        let b = store.app_id(r"C:\Games\game.exe").unwrap();
        let c = store.app_id(r"C:\Other\steam.exe").unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn usage_adds_up_within_a_day() {
        let store = Store::open_in_memory().unwrap();
        let app = store.app_id("app.exe").unwrap();
        let noon = T0 + 12 * 3_600;

        store.add_usage(app, noon, 0, 100, 1_000).unwrap();
        store.add_usage(app, noon + 61, 0, 50, 500).unwrap();
        store.add_usage(app, noon + DAY, 0, 9, 9).unwrap(); // next day

        assert_eq!(store.day_total(app, noon, 0).unwrap(), (150, 1_500));
    }

    #[test]
    fn days_follow_the_local_date() {
        let store = Store::open_in_memory().unwrap();
        let app = store.app_id("app.exe").unwrap();
        let plus_5_30 = 5 * 3_600 + 1_800;
        // 20:00 UTC on day N is 01:30 on day N+1 in UTC+5:30.
        let t = T0 + 20 * 3_600;

        store.add_usage(app, t, plus_5_30, 7, 70).unwrap();

        assert_eq!(store.day_total(app, t, plus_5_30).unwrap(), (7, 70));
        assert_eq!(store.day_total(app, t, 0).unwrap(), (0, 0));
        assert_eq!(store.day_total(app, t + DAY, plus_5_30).unwrap(), (0, 0));
    }

    fn a_block(app: &str) -> StoredLimit {
        StoredLimit {
            app: app.into(),
            name: "A".into(),
            blocked: true,
            up_bps: None,
            schedule: None,
            quota: None,
        }
    }

    #[test]
    fn limits_round_trip_and_survive_pruning() {
        let s = Store::open_in_memory().unwrap();
        let rule = a_block(r"c:\a.exe");
        s.put_limit(&rule).unwrap();
        s.put_limit(&rule).unwrap(); // replaces, no duplicate
        s.prune(4_000_000_000, 0).unwrap();
        assert_eq!(s.limits().unwrap(), vec![rule.clone()]);
        s.delete_limit(&rule.app).unwrap();
        assert!(s.limits().unwrap().is_empty());
    }

    #[test]
    fn a_cap_is_stored_with_the_rule() {
        let s = Store::open_in_memory().unwrap();
        let mut rule = a_block(r"c:\a.exe");
        rule.blocked = false;
        rule.up_bps = Some(125_000);
        s.put_limit(&rule).unwrap();
        assert_eq!(s.limits().unwrap(), vec![rule]);
    }

    #[test]
    fn the_prompt_is_on_until_switched_off() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.limit_prompt().unwrap());
        s.set_limit_prompt(false).unwrap();
        assert!(!s.limit_prompt().unwrap());
        s.set_limit_prompt(true).unwrap();
        assert!(s.limit_prompt().unwrap());
    }

    #[test]
    fn an_app_name_is_found_by_path() {
        let mut s = Store::open_in_memory().unwrap();
        s.add_usage_batch(T0, 0, &[row(r"c:\a.exe", "Nice Name", 1, 1)])
            .unwrap();
        assert_eq!(
            s.app_name(r"c:\a.exe").unwrap().as_deref(),
            Some("Nice Name")
        );
        assert_eq!(s.app_name(r"c:\none.exe").unwrap(), None);
    }

    #[test]
    fn a_version_4_database_gains_the_limit_tables() {
        let s = Store::open_in_memory().unwrap();
        s.conn
            .execute_batch("DROP TABLE limits; DROP TABLE settings; PRAGMA user_version=4")
            .unwrap();
        let s = Store::init(s.conn).unwrap();
        s.put_limit(&a_block(r"c:\a.exe")).unwrap();
        assert_eq!(s.limits().unwrap().len(), 1);
    }

    #[test]
    fn open_sets_schema_version() {
        let store = Store::open_in_memory().unwrap();
        let v: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, SCHEMA_VERSION);
    }

    #[test]
    fn recent_buckets_round_trip_and_are_replaced_whole() {
        let mut store = Store::open_in_memory().unwrap();
        assert_eq!(store.load_recent().unwrap(), None);

        let first = SavedRecent {
            began: 100,
            saved: 120,
            buckets: vec![(105, 1, 2), (110, 3, 4)],
        };
        store.save_recent(&first).unwrap();
        assert_eq!(store.load_recent().unwrap(), Some(first));

        // A second save replaces the first, including the times.
        let second = SavedRecent {
            began: 200,
            saved: 230,
            buckets: vec![(210, 5, 6)],
        };
        store.save_recent(&second).unwrap();
        assert_eq!(store.load_recent().unwrap(), Some(second));
    }

    #[test]
    fn a_newer_database_is_refused() {
        let store = Store::open_in_memory().unwrap();
        store
            .conn
            .execute_batch(&format!("PRAGMA user_version={}", SCHEMA_VERSION + 1))
            .unwrap();
        let err = Store::init(store.conn).err().unwrap();
        assert!(matches!(err, Error::TooNew { .. }), "{err:?}");
    }

    #[test]
    fn batch_writes_rows_and_keeps_names_current() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_usage_batch(
                T0,
                0,
                &[row("a.exe", "A", 1, 10), row("idle.exe", "Idle", 0, 0)],
            )
            .unwrap();
        store
            .add_usage_batch(T0 + 60, 0, &[row("a.exe", "Renamed", 2, 20)])
            .unwrap();

        let usage = store.query(&q(T0, T0 + 120, 60)).unwrap();

        // The idle app wrote nothing; the name is the latest one.
        assert_eq!(
            usage.apps,
            vec![AppUsage {
                path: "a.exe".into(),
                name: "Renamed".into(),
                up: 3,
                down: 30
            }]
        );
        assert_eq!(
            usage.buckets,
            vec![
                Bucket {
                    start: T0,
                    up: 1,
                    down: 10
                },
                Bucket {
                    start: T0 + 60,
                    up: 2,
                    down: 20
                },
            ]
        );
    }

    #[test]
    fn minute_buckets_are_dense_and_group_by_bucket() {
        let mut store = Store::open_in_memory().unwrap();
        // Minutes 0, 4 and 12 of an hour; 5-minute buckets.
        for (m, up, down) in [(0, 1, 10), (4, 2, 20), (12, 4, 40)] {
            store
                .add_usage_batch(T0 + m * 60, 0, &[row("a.exe", "A", up, down)])
                .unwrap();
        }

        let usage = store.query(&q(T0, T0 + 3_600, 300)).unwrap();

        assert_eq!(usage.buckets.len(), 12);
        assert_eq!((usage.buckets[0].up, usage.buckets[0].down), (3, 30));
        assert_eq!((usage.buckets[1].up, usage.buckets[1].down), (0, 0));
        assert_eq!((usage.buckets[2].up, usage.buckets[2].down), (4, 40));
        assert_eq!(usage.buckets[11].start, T0 + 11 * 300);
    }

    #[test]
    fn app_list_adds_up_to_the_buckets_and_filter_narrows_only_the_buckets() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .add_usage_batch(
                T0,
                0,
                &[
                    row("big.exe", "Big", 5, 500),
                    row("small.exe", "Small", 1, 10),
                ],
            )
            .unwrap();
        let mut query = q(T0, T0 + 3_600, 3_600);

        let all = store.query(&query).unwrap();
        let sum = |u: &Usage| {
            (
                u.buckets.iter().map(|b| b.up + b.down).sum::<i64>(),
                u.apps.iter().map(|a| a.up + a.down).sum::<i64>(),
            )
        };
        assert_eq!(sum(&all), (516, 516));
        assert_eq!(all.apps[0].name, "Big"); // busiest first

        query.app = Some("small.exe");
        let one = store.query(&query).unwrap();
        assert_eq!(one.buckets[0].down, 10);
        assert_eq!(one.apps.len(), 2);

        query.app = Some("never-seen.exe");
        let none = store.query(&query).unwrap();
        assert_eq!(
            none.buckets[0],
            Bucket {
                start: T0,
                up: 0,
                down: 0
            }
        );
        assert_eq!(none.apps.len(), 2);
    }

    #[test]
    fn day_buckets_start_at_local_midnight() {
        let mut store = Store::open_in_memory().unwrap();
        let offset = 5 * 3_600 + 1_800;
        // Local days D and D+1: 01:30 local on D+1 is 20:00 UTC on D.
        let late_on_d = T0 + 20 * 3_600;
        store
            .add_usage_batch(T0 + 3_600, offset, &[row("a.exe", "A", 1, 1)])
            .unwrap();
        store
            .add_usage_batch(late_on_d, offset, &[row("a.exe", "A", 2, 2)])
            .unwrap();
        let mut query = q(T0, T0 + 3 * DAY, DAY);
        query.utc_offset_secs = offset;

        let usage = store.query(&query).unwrap();

        // Local midnight of the day holding T0 + 1 h (06:30 local).
        let midnight = T0 - offset;
        assert_eq!(usage.buckets[0].start, midnight);
        assert_eq!(usage.buckets[1].start, midnight + DAY);
        assert_eq!((usage.buckets[0].up, usage.buckets[1].up), (1, 2));
    }

    #[test]
    fn apps_past_the_cap_fold_into_other() {
        let mut store = Store::open_in_memory().unwrap();
        let names: Vec<String> = (0..MAX_APP_ROWS + 3)
            .map(|i| format!("app{i}.exe"))
            .collect();
        let rows: Vec<UsageRow> = names
            .iter()
            .enumerate()
            .map(|(i, n)| row(n, n, 0, 1_000 - i as u64))
            .collect();
        store.add_usage_batch(T0, 0, &rows).unwrap();

        let usage = store.query(&q(T0, T0 + 60, 60)).unwrap();

        assert_eq!(usage.apps.len(), MAX_APP_ROWS + 1);
        let other = usage.apps.last().unwrap();
        assert_eq!((other.path.as_str(), other.name.as_str()), ("", OTHER_NAME));
        let listed: i64 = usage.apps.iter().map(|a| a.down).sum();
        assert_eq!(listed, usage.buckets[0].down);
    }

    #[test]
    fn bad_queries_are_refused() {
        let store = Store::open_in_memory().unwrap();
        let bad = |query: Query| matches!(store.query(&query), Err(Error::BadQuery(_)));

        assert!(bad(q(T0, T0, 60))); // empty
        assert!(bad(q(T0, T0 + 60, 0)));
        assert!(bad(q(T0, T0 + 600, 90))); // not whole minutes
        assert!(bad(q(T0, T0 + 3 * DAY, DAY + 60))); // days must be whole
        assert!(bad(q(T0, T0 + 4_000 * 60, 60))); // too many buckets
        let mut far = q(T0, T0 + 60, 60);
        far.utc_offset_secs = MAX_OFFSET_SECS + 1;
        assert!(bad(far));
        assert!(!bad(q(T0, T0 + MAX_BUCKETS * 60, 60)));
    }

    #[test]
    fn prune_drops_old_rows_and_orphan_apps() {
        let mut store = Store::open_in_memory().unwrap();
        let now = T0 + 800 * DAY;
        let old_minute = now - (MINUTE_RETENTION_DAYS + 1) * DAY;
        let old_day = now - (DAY_RETENTION_DAYS + 1) * DAY;
        store
            .add_usage_batch(old_minute, 0, &[row("old.exe", "Old", 1, 1)])
            .unwrap();
        store
            .add_usage_batch(old_day, 0, &[row("older.exe", "Older", 1, 1)])
            .unwrap();
        store
            .add_usage_batch(now, 0, &[row("now.exe", "Now", 1, 1)])
            .unwrap();

        store.prune(now, 0).unwrap();

        let minutes: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM usage_minute", [], |r| r.get(0))
            .unwrap();
        // old.exe's day row (31 d old) is still inside the 730-day retention.
        let days: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM usage_day", [], |r| r.get(0))
            .unwrap();
        let apps: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM apps", [], |r| r.get(0))
            .unwrap();
        assert_eq!((minutes, days, apps), (1, 2, 2));
    }

    #[test]
    fn data_survives_reopening_the_file() {
        let dir = std::env::temp_dir().join(format!("sluice-store-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.db");
        {
            let mut store = Store::open(&path).unwrap();
            store
                .add_usage_batch(T0, 0, &[row("a.exe", "A", 3, 30)])
                .unwrap();
        }

        let store = Store::open(&path).unwrap();
        let usage = store.query(&q(T0, T0 + 60, 60)).unwrap();
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!((usage.buckets[0].up, usage.buckets[0].down), (3, 30));
    }

    #[test]
    fn a_network_is_the_users_own_until_it_is_unmarked() {
        let s = Store::open_in_memory().unwrap();
        s.set_lockdown(true).unwrap();
        assert!(s.own_networks().unwrap().is_empty());
        for id in ["5b1f", "77aa", "5b1f"] {
            s.set_own_network(id, true).unwrap();
        }
        assert_eq!(
            s.own_networks().unwrap(),
            ["5b1f", "77aa"].map(String::from).into()
        );
        s.set_own_network("5b1f", false).unwrap();
        assert_eq!(s.own_networks().unwrap(), ["77aa".to_owned()].into());
    }
}
