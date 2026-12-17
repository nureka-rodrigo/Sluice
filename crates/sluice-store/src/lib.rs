//! Local usage history in SQLite (WAL mode): per-minute and per-day rollups.

use std::path::Path;

use rusqlite::{params, Connection};

/// Bump when the schema changes; migrations key off `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS apps (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,
    display_name TEXT
);
CREATE TABLE IF NOT EXISTS usage_minute (
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    minute  INTEGER NOT NULL, -- unix time / 60
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (app_id, minute)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS usage_day (
    app_id  INTEGER NOT NULL REFERENCES apps(id),
    day     INTEGER NOT NULL, -- unix time / 86400 (UTC)
    up      INTEGER NOT NULL DEFAULT 0,
    down    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (app_id, day)
) WITHOUT ROWID;
";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    TooNew { found: i64, supported: i64 },
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Store {
    conn: Connection,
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
        conn.execute_batch(&format!("PRAGMA user_version={SCHEMA_VERSION}"))?;
        Ok(Self { conn })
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

    /// Add bytes to an app's minute bucket and its day bucket.
    pub fn add_usage(&self, app_id: i64, unix_secs: i64, up: u64, down: u64) -> Result<()> {
        let (up, down) = (clamp(up), clamp(down));
        let minute = unix_secs.div_euclid(60);
        let day = unix_secs.div_euclid(86_400);
        self.conn.execute(
            "INSERT INTO usage_minute (app_id, minute, up, down) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(app_id, minute) DO UPDATE SET up = up + ?3, down = down + ?4",
            params![app_id, minute, up, down],
        )?;
        self.conn.execute(
            "INSERT INTO usage_day (app_id, day, up, down) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(app_id, day) DO UPDATE SET up = up + ?3, down = down + ?4",
            params![app_id, day, up, down],
        )?;
        Ok(())
    }

    /// (up, down) bytes for one app on one UTC day.
    pub fn day_total(&self, app_id: i64, unix_secs: i64) -> Result<(i64, i64)> {
        let day = unix_secs.div_euclid(86_400);
        let row = self.conn.query_row(
            "SELECT COALESCE(SUM(up), 0), COALESCE(SUM(down), 0)
             FROM usage_day WHERE app_id = ?1 AND day = ?2",
            params![app_id, day],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok(row)
    }
}

/// SQLite integers are i64; byte counts that large are not realistic.
fn clamp(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let noon = 20_000 * 86_400 + 12 * 3_600;

        store.add_usage(app, noon, 100, 1_000).unwrap();
        store.add_usage(app, noon + 61, 50, 500).unwrap();
        store.add_usage(app, noon + 86_400, 9, 9).unwrap(); // next day

        assert_eq!(store.day_total(app, noon).unwrap(), (150, 1_500));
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
}
