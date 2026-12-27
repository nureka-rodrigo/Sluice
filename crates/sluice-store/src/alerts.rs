//! Alerts the service raises, and the programs it has seen online.

use rusqlite::{params, Connection, OptionalExtension};
use sluice_core::{version_key, AppId};

use crate::traffic::HOUR;
use crate::{Result, Store, DAY, DAY_RETENTION_DAYS};

/// How long an alert is kept.
pub const ALERT_KEEP_DAYS: i64 = 31;
/// The most alerts of each kind kept, the oldest dropped first, so that many
/// of one kind cannot push out the other.
pub const MAX_ALERTS: i64 = 500;
/// The most one query returns.
pub const MAX_ALERT_ROWS: i64 = 100;
/// Most new values of a setting that get an alert each. More are told as one.
const TOLD_EACH: usize = 3;
/// Most values of one setting remembered. The longest unseen go first.
const MAX_SEEN_VALUES: i64 = 8_000;
/// Most alerts a day about one setting of one owner, so that a value someone
/// keeps changing cannot push the other alerts out.
const MAX_SETTING_ALERTS_A_DAY: i64 = 5;
/// The separate hours a private network is watched before a device is news.
const DEVICE_LEARN_HOURS: i64 = 8;
/// How far back an app's usual upload is measured.
pub const UPLOAD_HISTORY_DAYS: i64 = 14;

/// Longest path and name an alert carries, in characters, as in the live view.
const MAX_PATH_CHARS: usize = 1024;
const MAX_NAME_CHARS: usize = 256;
/// The most programs remembered, those unseen the longest dropped first.
const MAX_PROGRAMS: i64 = 20_000;

use crate::BLOCK_NEW;

/// The `settings` key for when new-app alerts begin after a fresh install.
const QUIET_UNTIL: &str = "alerts_quiet_until";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// A program's first internet traffic.
    NewApp,
    /// Far more upload than the app usually does.
    UnusualUpload,
    /// A DNS server nobody had set here before.
    DnsChanged,
    /// A proxy a user had not had before.
    ProxyChanged,
    /// A new line in the hosts file.
    HostsChanged,
    /// A device not seen on a private network before.
    NewDevice,
}

impl AlertKind {
    /// Only codes written by [`AlertKind::code`] are stored.
    fn from_code(code: i64) -> Self {
        match code {
            0 => Self::NewApp,
            2 => Self::DnsChanged,
            3 => Self::ProxyChanged,
            4 => Self::HostsChanged,
            5 => Self::NewDevice,
            _ => Self::UnusualUpload,
        }
    }

    fn code(self) -> i64 {
        match self {
            Self::NewApp => 0,
            Self::UnusualUpload => 1,
            Self::DnsChanged => 2,
            Self::ProxyChanged => 3,
            Self::HostsChanged => 4,
            Self::NewDevice => 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// Rises with each alert and is never used again.
    pub id: i64,
    /// Unix seconds.
    pub at: i64,
    pub kind: AlertKind,
    /// The executable's path when the alert was raised.
    pub app: String,
    pub name: String,
    /// Bytes uploaded, for an unusual upload.
    pub bytes: u64,
}

/// One value of a watched setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingValue {
    /// What it is told apart by.
    pub key: String,
    /// What an alert shows of it. Empty when nothing may be shown.
    pub shown: String,
}

fn cut(s: &str, max: usize) -> &str {
    s.char_indices().nth(max).map_or(s, |(end, _)| &s[..end])
}

/// What makes two paths the same program: an update into a new version folder
/// is not a new one.
pub fn program_key(path: &str) -> String {
    cut(&version_key(&AppId(path.to_owned())), MAX_PATH_CHARS).to_owned()
}

fn insert_alert(
    conn: &Connection,
    now_secs: i64,
    kind: AlertKind,
    app: &str,
    name: &str,
    bytes: u64,
) -> Result<()> {
    conn.execute(
        "INSERT INTO alerts (at, kind, app, name, program, bytes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            now_secs,
            kind.code(),
            cut(app, MAX_PATH_CHARS),
            cut(name, MAX_NAME_CHARS),
            program_key(app),
            i64::try_from(bytes).unwrap_or(i64::MAX)
        ],
    )?;
    conn.execute(
        "DELETE FROM alerts WHERE kind = ?1 AND id <= (
             SELECT id FROM alerts WHERE kind = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
        params![kind.code(), MAX_ALERTS],
    )?;
    Ok(())
}

impl Store {
    /// Set up alerts in a database that has had none: `found` is the schema
    /// it was opened with. Programs already in the history are not new. With
    /// no traffic history to learn them from (a fresh install, or one from
    /// before it was kept), the first day is quiet while everything appears.
    pub(crate) fn start_alerts(&self, found: i64) -> Result<()> {
        if found < 3 {
            return self.quiet_for_a_day();
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "SELECT path FROM apps WHERE id IN (
                     SELECT app_id FROM traffic_minute WHERE scope = 0
                     UNION SELECT app_id FROM traffic_hour WHERE scope = 0
                     UNION SELECT app_id FROM traffic_day WHERE scope = 0)",
            )?;
            let mut add = tx.prepare(
                "INSERT OR IGNORE INTO known_programs (program, seen)
                 VALUES (?1, CAST(strftime('%s', 'now') AS INTEGER))",
            )?;
            let mut paths = stmt.query([])?;
            while let Some(row) = paths.next()? {
                add.execute(params![program_key(&row.get::<_, String>(0)?)])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn quiet_for_a_day(&self) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO settings (key, value)
             VALUES (?1, CAST(strftime('%s', 'now') AS INTEGER) + ?2)",
            params![QUIET_UNTIL, DAY],
        )?;
        Ok(())
    }

    /// End the quiet day after a fresh install at once. For tests, which
    /// make their database just now.
    #[doc(hidden)]
    pub fn end_quiet(&self) -> Result<()> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", params![QUIET_UNTIL])?;
        Ok(())
    }

    /// Note that the program at `app` was online, and raise an alert if this
    /// is the first time, outside the quiet day.
    /// With new programs to be blocked, the alert comes with a mark to do so.
    pub fn saw_online(&self, app: &str, name: &str, now_secs: i64) -> Result<()> {
        let program = program_key(app);
        // Together, so a program is never taken as known without its alert.
        let tx = self.conn.unchecked_transaction()?;
        let new = tx.execute(
            "INSERT OR IGNORE INTO known_programs (program, seen) VALUES (?1, ?2)",
            params![program, now_secs],
        )? == 1;
        if new {
            let quiet_until: Option<i64> = tx
                .query_row(
                    "SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1",
                    params![QUIET_UNTIL],
                    |r| r.get(0),
                )
                .optional()?;
            // More than a day ahead means the clock was wrong when it was set.
            let quiet =
                quiet_until.is_some_and(|until| now_secs < until && until <= now_secs + DAY);
            if !quiet {
                insert_alert(&tx, now_secs, AlertKind::NewApp, app, name, 0)?;
                // With the alert, so that a stop before the block cannot lose it.
                tx.execute(
                    "INSERT OR REPLACE INTO new_blocks (app, done)
                     SELECT ?1, 0 FROM settings WHERE key = ?2 AND value = 'on'",
                    params![app, BLOCK_NEW],
                )?;
            }
        } else {
            tx.execute(
                "UPDATE known_programs SET seen = ?2 WHERE program = ?1 AND seen < ?2 - ?3",
                params![program, now_secs, DAY],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// When new programs start to be told of and blocked, while the quiet day
    /// after a fresh install lasts.
    pub fn quiet_until(&self, now_secs: i64) -> Result<Option<i64>> {
        let until: Option<i64> = self
            .conn
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1",
                params![QUIET_UNTIL],
                |r| r.get(0),
            )
            .optional()?;
        Ok(until.filter(|&until| now_secs < until && until <= now_secs + DAY))
    }

    fn new_blocks(&self, done: bool) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT app FROM new_blocks WHERE done = ?1")?;
        let apps = stmt.query_map(params![done], |r| r.get(0))?;
        Ok(apps.collect::<std::result::Result<_, _>>()?)
    }

    /// New programs that are still to be blocked.
    pub fn blocks_pending(&self) -> Result<Vec<String>> {
        self.new_blocks(false)
    }

    /// Programs that were blocked for being new.
    pub fn blocked_new(&self) -> Result<Vec<String>> {
        self.new_blocks(true)
    }

    /// Note that `app` has been blocked for being new.
    pub fn mark_blocked_new(&self, app: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO new_blocks (app, done) VALUES (?1, 1)",
            params![app],
        )?;
        Ok(())
    }

    /// Drop the mark of every version of `app`.
    pub fn forget_new(&self, app: &str) -> Result<()> {
        let program = program_key(app);
        for marked in self
            .blocks_pending()?
            .into_iter()
            .chain(self.blocked_new()?)
        {
            if program_key(&marked) == program {
                self.conn
                    .execute("DELETE FROM new_blocks WHERE app = ?1", params![marked])?;
            }
        }
        Ok(())
    }

    /// Drop every block still to be made.
    pub fn forget_pending(&self) -> Result<()> {
        self.conn
            .execute("DELETE FROM new_blocks WHERE done = 0", [])?;
        Ok(())
    }

    /// Note what a setting holds now, and raise an alert for each value never
    /// seen in it before. The first look only remembers. `scope` says whose
    /// setting it is, and is not told. An alert names the value, or with many
    /// at once carries their number as its bytes.
    pub fn note_setting(
        &self,
        kind: AlertKind,
        scope: &str,
        values: &[SettingValue],
        now_secs: i64,
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let code = kind.code();
        let mut new = Vec::new();
        let first;
        {
            let mut add = tx.prepare_cached(
                "INSERT OR IGNORE INTO seen_settings (kind, scope, value, seen)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            // Written once a day at most, to tell what is long gone.
            let mut still = tx.prepare_cached(
                "UPDATE seen_settings SET seen = ?4
                 WHERE kind = ?1 AND scope = ?2 AND value = ?3 AND seen <= ?4 - ?5",
            )?;
            // The empty value marks that a first look was made.
            first = add.execute(params![code, scope, "", now_secs])? == 1;
            still.execute(params![code, scope, "", now_secs, DAY])?;
            for value in values {
                if add.execute(params![code, scope, value.key, now_secs])? == 1 {
                    new.push(value.shown.as_str());
                } else {
                    still.execute(params![code, scope, value.key, now_secs, DAY])?;
                }
            }
        }
        if !new.is_empty() {
            tx.execute(
                "DELETE FROM seen_settings WHERE kind = ?1 AND scope = ?2 AND value IN (
                     SELECT value FROM seen_settings
                     WHERE kind = ?1 AND scope = ?2 AND value != ''
                     ORDER BY seen DESC LIMIT -1 OFFSET ?3)",
                params![code, scope, MAX_SEEN_VALUES],
            )?;
        }
        if !first && !new.is_empty() {
            let told: i64 = tx.query_row(
                "SELECT COUNT(*) FROM alerts
                 WHERE kind = ?1 AND program = ?2 AND at > ?3 - ?4 AND at <= ?3",
                params![code, scope, now_secs, DAY],
                |r| r.get(0),
            )?;
            let (name, count) = match new.len() {
                n if n > TOLD_EACH => (vec![""], n as u64),
                _ => (new, 0),
            };
            let room = usize::try_from(MAX_SETTING_ALERTS_A_DAY - told).unwrap_or(0);
            for name in name.into_iter().take(room) {
                insert_alert(&tx, now_secs, kind, "", name, count)?;
                tx.execute(
                    "UPDATE alerts SET program = ?1 WHERE id = last_insert_rowid()",
                    [scope],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Note the devices heard on a private network, and raise an alert for
    /// each MAC not seen there before. A network is only listened to until it
    /// has been watched in `DEVICE_LEARN_HOURS` separate hours, however far
    /// apart, as devices come and go. One there is no room to tell of today is
    /// not remembered, so that it is told later.
    pub fn note_devices(
        &self,
        network: &str,
        devices: &[SettingValue],
        now_secs: i64,
    ) -> Result<()> {
        // Nothing heard is nothing learnt, as just after joining.
        if devices.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        let code = AlertKind::NewDevice.code();
        // The hours watched are kept as values that no MAC can be: a tab first.
        let watched: i64 = tx.query_row(
            "SELECT COUNT(*) FROM seen_settings
             WHERE kind = ?1 AND scope = ?2 AND value >= char(9) AND value < char(10)",
            params![code, network],
            |r| r.get(0),
        )?;
        let learning = watched < DEVICE_LEARN_HOURS;
        let mut new = Vec::new();
        {
            let mut add = tx.prepare_cached(
                "INSERT OR IGNORE INTO seen_settings (kind, scope, value, seen)
                 VALUES (?1, ?2, ?3, ?4)",
            )?;
            // Written once a day at most, so that a network in use is not
            // forgotten, nor the devices on it.
            let mut still = tx.prepare_cached(
                "UPDATE seen_settings SET seen = ?4
                 WHERE kind = ?1 AND scope = ?2 AND value = ?3 AND seen <= ?4 - ?5",
            )?;
            tx.execute(
                "UPDATE seen_settings SET seen = ?3
                 WHERE kind = ?1 AND scope = ?2 AND value >= char(9) AND value < char(10)
                   AND seen <= ?3 - ?4",
                params![code, network, now_secs, DAY],
            )?;
            if learning {
                let hour = format!("\t{}", now_secs.div_euclid(3_600));
                add.execute(params![code, network, hour, now_secs])?;
            }
            for device in devices {
                if still.execute(params![code, network, device.key, now_secs, DAY])? == 1 {
                    continue;
                }
                let known: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM seen_settings
                     WHERE kind = ?1 AND scope = ?2 AND value = ?3)",
                    params![code, network, device.key],
                    |r| r.get(0),
                )?;
                if !known {
                    new.push(device);
                }
            }
        }
        if !learning && !new.is_empty() {
            let told: i64 = tx.query_row(
                "SELECT COUNT(*) FROM alerts
                 WHERE kind = ?1 AND program = ?2 AND at > ?3 - ?4 AND at <= ?3",
                params![code, network, now_secs, DAY],
                |r| r.get(0),
            )?;
            let room = usize::try_from(MAX_SETTING_ALERTS_A_DAY - told).unwrap_or(0);
            // One alert with their number speaks for all of many.
            let alerts = match new.len() {
                n if n > TOLD_EACH && room > 0 => vec![("", n as u64)],
                n => {
                    new.truncate(n.min(room));
                    new.iter().map(|d| (d.shown.as_str(), 0)).collect()
                }
            };
            for (name, count) in alerts {
                insert_alert(&tx, now_secs, AlertKind::NewDevice, "", name, count)?;
                tx.execute(
                    "UPDATE alerts SET program = ?1 WHERE id = last_insert_rowid()",
                    [network],
                )?;
            }
        }
        for device in &new {
            tx.execute(
                "INSERT OR IGNORE INTO seen_settings (kind, scope, value, seen)
                 VALUES (?1, ?2, ?3, ?4)",
                params![code, network, device.key, now_secs],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Take the program at `app` as seen already: the user has chosen for it,
    /// so its first traffic is not news.
    pub fn mark_known(&self, app: &str, now_secs: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO known_programs (program, seen) VALUES (?1, ?2)",
            params![program_key(app), now_secs],
        )?;
        Ok(())
    }

    /// The ids of every version of `program` in the history.
    fn ids_of(&self, program: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT id, path FROM apps")?;
        let ids = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|row| match row {
                Ok((id, path)) => (program_key(&path) == program).then(|| Ok(id.to_string())),
                Err(e) => Some(Err(e)),
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(ids)
    }

    /// Internet traffic, up and down, of each path on the local days from
    /// `from_day` to `to_day`, both included (day numbers as history keys
    /// them). Bytes with no address count, as against a data plan.
    pub fn used_on(&self, from_day: i64, to_day: i64) -> Result<Vec<(String, u64)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT a.path, SUM(t.up + t.down) FROM traffic_day t
             JOIN apps a ON a.id = t.app_id
             WHERE t.day BETWEEN ?1 AND ?2 AND t.scope != 1
             GROUP BY t.app_id",
        )?;
        let rows = stmt.query_map(params![from_day, to_day], |r| {
            let used: i64 = r.get(1)?;
            Ok((r.get(0)?, u64::try_from(used).unwrap_or(0)))
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The average upload off the local network of `program` in an hour it did
    /// so, over the days before `before_hour` (a unix hour). `None` with no
    /// earlier history.
    pub fn upload_per_active_hour(&self, program: &str, before_hour: i64) -> Result<Option<u64>> {
        let ids = self.ids_of(program)?;
        if ids.is_empty() {
            return Ok(None);
        }
        // The ids are numbers read from the table just above. Bytes with no
        // address (scope 2) count, as they do against a data plan.
        let sql = format!(
            "SELECT COALESCE(SUM(up), 0), COUNT(DISTINCT hour) FROM traffic_hour
             WHERE hour >= ?1 AND hour < ?2 AND scope != 1 AND up > 0 AND app_id IN ({})",
            ids.join(",")
        );
        let from = before_hour - UPLOAD_HISTORY_DAYS * DAY / HOUR;
        let (up, hours): (i64, i64) =
            self.conn.query_row(&sql, params![from, before_hour], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok((hours > 0).then(|| u64::try_from(up / hours).unwrap_or(0)))
    }

    /// Whether `program` has had an alert of `kind` in the day up to `now_secs`.
    pub fn alerted_today(&self, kind: AlertKind, program: &str, now_secs: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM alerts
                 WHERE kind = ?1 AND program = ?2 AND at > ?3 - ?4 AND at <= ?3)",
            params![kind.code(), program, now_secs, DAY],
            |r| r.get(0),
        )?)
    }

    /// Raise an alert. `bytes` is 0 where it says nothing.
    pub fn add_alert(
        &self,
        now_secs: i64,
        kind: AlertKind,
        app: &str,
        name: &str,
        bytes: u64,
    ) -> Result<()> {
        insert_alert(&self.conn, now_secs, kind, app, name, bytes)
    }

    /// The oldest alerts numbered above `after`, oldest first, and the number
    /// of the newest one there is (0 with none). Ask again after the last one
    /// until its number is that newest one.
    pub fn alerts_after(&self, after: i64) -> Result<(Vec<Alert>, i64)> {
        let latest = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM alerts", [], |r| r.get(0))?;
        let mut stmt = self.conn.prepare(
            "SELECT id, at, kind, app, name, bytes FROM alerts
             WHERE id > ?1 ORDER BY id LIMIT ?2",
        )?;
        let alerts = stmt
            .query_map(params![after, MAX_ALERT_ROWS], |r| {
                Ok(Alert {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    kind: AlertKind::from_code(r.get(2)?),
                    app: r.get(3)?,
                    name: r.get(4)?,
                    bytes: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok((alerts, latest))
    }

    pub(crate) fn prune_alerts(&self, now_secs: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM alerts WHERE at < ?1",
            params![now_secs - ALERT_KEEP_DAYS * DAY],
        )?;
        self.conn.execute(
            "DELETE FROM seen_settings WHERE seen < ?1",
            params![now_secs - DAY_RETENTION_DAYS * DAY],
        )?;
        // As long as the history of the apps themselves.
        self.conn.execute(
            "DELETE FROM known_programs WHERE seen < ?1",
            params![now_secs - DAY_RETENTION_DAYS * DAY],
        )?;
        self.conn.execute(
            "DELETE FROM known_programs WHERE program IN (
                 SELECT program FROM known_programs ORDER BY seen DESC LIMIT -1 OFFSET ?1)",
            params![MAX_PROGRAMS],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scope, TrafficRow};

    const NOW: i64 = 1_800_000_000;

    fn moved<'a>(app: &'a str, scope: Scope, up: u64) -> TrafficRow<'a> {
        TrafficRow {
            app,
            app_name: "A",
            host: "example.com",
            ip: None,
            kind: "HTTPS",
            scope,
            up,
            down: 1,
        }
    }

    fn apps_alerted(s: &Store) -> Vec<String> {
        let (alerts, _) = s.alerts_after(0).unwrap();
        alerts.into_iter().map(|a| a.app).collect()
    }

    fn told(s: &Store) -> Vec<(AlertKind, String, u64)> {
        let (alerts, _) = s.alerts_after(0).unwrap();
        alerts
            .into_iter()
            .map(|a| (a.kind, a.name, a.bytes))
            .collect()
    }

    #[test]
    fn a_setting_is_told_only_for_what_was_never_in_it() {
        let s = Store::open_in_memory().unwrap();
        let note = |scope: &str, at: i64, values: &[&str]| {
            let values: Vec<SettingValue> = values
                .iter()
                .map(|v| SettingValue {
                    key: (*v).to_owned(),
                    shown: (*v).to_owned(),
                })
                .collect();
            s.note_setting(AlertKind::DnsChanged, scope, &values, at)
                .unwrap();
        };
        // The first look, even an empty one, only remembers.
        note("", NOW, &[]);
        note("u", NOW, &["9.9.9.9"]);
        assert!(told(&s).is_empty());
        note("", NOW, &["1.1.1.1"]);
        // Gone and back, as with a VPN.
        note("", NOW, &[]);
        note("", NOW, &["1.1.1.1"]);
        assert_eq!(told(&s), [(AlertKind::DnsChanged, "1.1.1.1".to_owned(), 0)]);
        // Many at once are one alert.
        note("", NOW, &["a", "b", "c", "d"]);
        assert_eq!(told(&s)[1], (AlertKind::DnsChanged, String::new(), 4));
        // One that keeps changing is told a few times a day, and again later.
        for i in 0..20 {
            note("u", NOW, &[&format!("10.0.0.{i}")]);
        }
        assert_eq!(told(&s).len(), 2 + MAX_SETTING_ALERTS_A_DAY as usize);
        note("u", NOW + DAY, &["10.0.1.1"]);
        assert_eq!(told(&s).len(), 3 + MAX_SETTING_ALERTS_A_DAY as usize);
    }

    /// Look at a network's devices at `at`.
    fn look(s: &Store, at: i64, macs: &[&str]) {
        let devices: Vec<SettingValue> = macs
            .iter()
            .map(|m| SettingValue {
                key: (*m).to_owned(),
                shown: (*m).to_owned(),
            })
            .collect();
        s.note_devices("home", &devices, at).unwrap();
    }

    fn new_devices(s: &Store) -> Vec<String> {
        told(s).into_iter().map(|(_, name, _)| name).collect()
    }

    #[test]
    fn a_network_is_learnt_by_the_hours_it_is_watched() {
        let s = Store::open_in_memory().unwrap();
        // Two hours one evening, and nothing for a week.
        look(&s, NOW, &["router"]);
        look(&s, NOW + 60, &["router", "phone"]);
        look(&s, NOW + 3_600, &["router"]);
        look(&s, NOW + 7 * DAY, &["router", "console"]);
        assert!(new_devices(&s).is_empty(), "three hours are not enough");
        // Looks that heard nothing do not count.
        for hour in 0..20 {
            look(&s, NOW + 7 * DAY + hour * 3_600 + 1, &[]);
        }
        for hour in 1..=5 {
            look(&s, NOW + 7 * DAY + hour * 3_600, &["router"]);
        }
        assert!(new_devices(&s).is_empty());
        look(&s, NOW + 8 * DAY, &["router", "stranger"]);
        assert_eq!(new_devices(&s), ["stranger"]);
        // Once only, and a clock set back does not start the learning again.
        look(&s, NOW - 400 * DAY, &["stranger", "other"]);
        assert_eq!(new_devices(&s), ["stranger", "other"]);
    }

    #[test]
    fn a_device_there_is_no_room_to_tell_of_is_told_later() {
        let s = Store::open_in_memory().unwrap();
        for hour in 0..DEVICE_LEARN_HOURS {
            look(&s, NOW + hour * 3_600, &["router"]);
        }
        let later = NOW + 10 * DAY;
        for i in 0..MAX_SETTING_ALERTS_A_DAY {
            look(&s, later, &[&format!("d{i}")]);
        }
        look(&s, later, &["stranger"]);
        assert_eq!(new_devices(&s).len(), MAX_SETTING_ALERTS_A_DAY as usize);
        look(&s, later + DAY, &["stranger"]);
        assert_eq!(new_devices(&s).last().unwrap(), "stranger");
        // Many at once are one alert, and all of them are then known.
        look(&s, later + 3 * DAY, &["a", "b", "c", "d"]);
        let count = told(&s).len();
        assert_eq!(told(&s)[count - 1].2, 4);
        look(&s, later + 5 * DAY, &["a", "b", "c", "d"]);
        assert_eq!(told(&s).len(), count);
    }

    #[test]
    fn a_new_program_is_marked_to_be_blocked_only_while_asked() {
        let s = Store::open_in_memory().unwrap();
        s.saw_online(r"c:\a.exe", "A", 4_000_000_000).unwrap();
        assert!(s.blocks_pending().unwrap().is_empty());
        s.set_block_new(true).unwrap();
        s.saw_online(r"c:\app-1.0\b.exe", "B", 4_000_000_000)
            .unwrap();
        assert_eq!(s.blocks_pending().unwrap(), [r"c:\app-1.0\b.exe"]);
        s.mark_blocked_new(r"c:\app-1.0\b.exe").unwrap();
        assert!(s.blocks_pending().unwrap().is_empty());
        s.forget_new(r"c:\app-1.1\b.exe").unwrap();
        assert!(s.blocked_new().unwrap().is_empty());

        // The user chose first.
        s.mark_known(r"c:\c.exe", 4_000_000_000).unwrap();
        s.saw_online(r"c:\c.exe", "C", 4_000_000_000).unwrap();
        s.saw_online(r"c:\d.exe", "D", 4_000_000_000).unwrap();
        s.set_block_new(false).unwrap();
        assert!(s.blocks_pending().unwrap().is_empty());
    }

    #[test]
    fn a_program_is_new_once_and_quietly_on_a_fresh_install() {
        let s = Store::open_in_memory().unwrap();
        // The database was made just now.
        let now: i64 = s
            .conn
            .query_row("SELECT CAST(strftime('%s', 'now') AS INTEGER)", [], |r| {
                r.get(0)
            })
            .unwrap();
        s.saw_online(r"c:\early.exe", "E", now).unwrap();
        s.saw_online(r"c:\early.exe", "E", now + 2 * DAY).unwrap();
        s.saw_online(r"c:\late\app-1.0\a.exe", "A", now + 2 * DAY)
            .unwrap();
        s.saw_online(r"c:\late\app-1.1\a.exe", "A", now + 2 * DAY)
            .unwrap();
        assert_eq!(apps_alerted(&s), [r"c:\late\app-1.0\a.exe"]);
        // A clock that was far ahead at install does not silence it for good.
        s.saw_online(r"c:\back.exe", "B", now - 40 * DAY).unwrap();
        assert_eq!(apps_alerted(&s).len(), 2);
    }

    #[test]
    fn upgrading_knows_the_programs_already_online() {
        let mut s = Store::open_in_memory().unwrap();
        s.add_traffic_batch(
            NOW,
            0,
            &[
                moved(r"c:\app-1.0.1\a.exe", Scope::Internet, 1),
                moved(r"c:\lan.exe", Scope::Local, 1),
            ],
        )
        .unwrap();
        s.conn
            .execute_batch(
                "DROP TABLE alerts; DROP TABLE known_programs; DELETE FROM settings;
                 PRAGMA user_version=5",
            )
            .unwrap();
        let s = Store::init(s.conn).unwrap();
        // No quiet day, and only what was on the internet counts as known.
        s.saw_online(r"c:\app-1.0.2\a.exe", "A", NOW).unwrap();
        s.saw_online(r"c:\lan.exe", "L", NOW).unwrap();
        assert_eq!(apps_alerted(&s), [r"c:\lan.exe"]);
    }

    #[test]
    fn the_usual_upload_is_per_hour_online_across_versions() {
        let mut s = Store::open_in_memory().unwrap();
        let hour = NOW / HOUR;
        let mut add = |hours_ago: i64, app: &str, up| {
            s.add_traffic_batch(
                (hour - hours_ago) * HOUR,
                0,
                &[moved(app, Scope::Internet, up)],
            )
            .unwrap();
        };
        add(30, r"c:\app-1.0.0\a.exe", 100);
        add(2, r"c:\app-1.0.1\a.exe", 300);
        // Too old, and the window being judged.
        add(15 * 24, r"c:\app-1.0.0\a.exe", 1_000_000);
        add(0, r"c:\app-1.0.1\a.exe", 1_000_000);
        let key = r"c:\app-*\a.exe";
        assert_eq!(s.upload_per_active_hour(key, hour).unwrap(), Some(200));
        assert_eq!(s.upload_per_active_hour(r"c:\b.exe", hour).unwrap(), None);
    }

    #[test]
    fn alerts_are_paged_from_the_oldest_and_bounded_by_kind() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.alerts_after(0).unwrap(), (Vec::new(), 0));
        s.add_alert(NOW - 32 * DAY, AlertKind::NewApp, r"c:\old.exe", "Old", 0)
            .unwrap();
        let long = format!(r"c:\up-1.0\{}.exe", "a".repeat(2000));
        s.add_alert(NOW, AlertKind::UnusualUpload, &long, &"n".repeat(999), 7)
            .unwrap();
        let (alerts, latest) = s.alerts_after(1).unwrap();
        assert_eq!(latest, 2);
        assert_eq!((alerts[0].id, alerts[0].bytes), (2, 7));
        assert_eq!(alerts[0].app.len(), MAX_PATH_CHARS);
        assert_eq!(alerts[0].name.len(), MAX_NAME_CHARS);
        let program = program_key(&long);
        let today = |kind, at| s.alerted_today(kind, &program, at).unwrap();
        assert!(today(AlertKind::UnusualUpload, NOW + 60));
        assert!(!today(AlertKind::NewApp, NOW + 60));
        assert!(!today(AlertKind::UnusualUpload, NOW + 2 * DAY));
        // Raised while the clock was ahead.
        assert!(!today(AlertKind::UnusualUpload, NOW - 2 * DAY));

        s.prune_alerts(NOW).unwrap();
        assert_eq!(s.alerts_after(0).unwrap().0.len(), 1);
        for _ in 0..MAX_ALERTS + 5 {
            s.add_alert(NOW, AlertKind::NewApp, r"c:\a.exe", "A", 0)
                .unwrap();
        }
        // The flood of new apps left the upload alert alone.
        let (mut after, mut seen) = (0, Vec::new());
        loop {
            let (page, latest) = s.alerts_after(after).unwrap();
            assert!(page.len() as i64 <= MAX_ALERT_ROWS);
            after = page.last().unwrap().id;
            seen.extend(page);
            if after == latest {
                break;
            }
        }
        assert_eq!(seen.len() as i64, MAX_ALERTS + 1);
        assert_eq!(seen[0].kind, AlertKind::UnusualUpload);
        assert!(seen.windows(2).all(|w| w[0].id < w[1].id));
    }
}
