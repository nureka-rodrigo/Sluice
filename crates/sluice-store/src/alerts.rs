//! Alerts the service raises, and the programs it has seen online.

use rusqlite::{params, OptionalExtension};

use crate::traffic::HOUR;
use crate::{Result, Store, DAY};

/// How long an alert is kept.
pub const ALERT_KEEP_DAYS: i64 = 31;
/// The most alerts kept, the oldest dropped first.
pub const MAX_ALERTS: i64 = 500;
/// The most one query returns.
pub const MAX_ALERT_ROWS: i64 = 100;
/// How far back an app's usual upload is measured.
pub const UPLOAD_HISTORY_DAYS: i64 = 14;

/// The `settings` key for when new-app alerts begin after a fresh install.
const QUIET_UNTIL: &str = "alerts_quiet_until";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    /// A program's first internet traffic.
    NewApp,
    /// Far more upload than the app usually does.
    UnusualUpload,
}

impl AlertKind {
    fn code(self) -> i64 {
        match self {
            Self::NewApp => 0,
            Self::UnusualUpload => 1,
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

/// A path with the version numbers in its folders replaced, so that an update
/// into a new folder is still the same program. The file name is left alone.
pub fn program_key(path: &str) -> String {
    let split = path.rfind(['\\', '/']).map_or(0, |i| i + 1);
    let (folders, file) = path.split_at(split);
    let mut out = String::with_capacity(path.len());
    let mut chars = folders.chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            out.push(c);
            continue;
        }
        let mut run = String::from(c);
        let mut dotted = false;
        while let Some(&next) = chars.peek() {
            if next.is_ascii_digit() {
                run.push(next);
            } else if next == '.' && {
                let mut ahead = chars.clone();
                ahead.next();
                ahead.peek().is_some_and(char::is_ascii_digit)
            } {
                dotted = true;
                run.push(next);
            } else {
                break;
            }
            chars.next();
        }
        // A lone number, as in "Python312", is part of the name.
        out.push_str(if dotted { "*" } else { &run });
    }
    out.push_str(file);
    out
}

impl Store {
    /// Set up alerts in a database that has had none: `found` is the schema
    /// it was opened with. Programs already in the history are not new, and a
    /// fresh install is quiet for a day while everything on the PC appears.
    pub(crate) fn start_alerts(&self, found: i64) -> Result<()> {
        if found == 0 {
            self.conn.execute(
                "INSERT OR IGNORE INTO settings (key, value)
                 VALUES (?1, CAST(strftime('%s', 'now') AS INTEGER) + ?2)",
                params![QUIET_UNTIL, DAY],
            )?;
            return Ok(());
        }
        let mut stmt = self.conn.prepare(
            "SELECT path FROM apps WHERE id IN (
                 SELECT app_id FROM traffic_minute WHERE scope = 0
                 UNION SELECT app_id FROM traffic_hour WHERE scope = 0
                 UNION SELECT app_id FROM traffic_day WHERE scope = 0)",
        )?;
        let paths = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for path in paths {
            self.add_program(&program_key(&path))?;
        }
        Ok(())
    }

    fn add_program(&self, program: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT OR IGNORE INTO known_programs (program) VALUES (?1)",
            params![program],
        )? == 1)
    }

    /// Note that `program` was online. `true` when that is worth an alert:
    /// the first time, outside the quiet day after a fresh install.
    pub fn note_program(&self, program: &str, now_secs: i64) -> Result<bool> {
        if !self.add_program(program)? {
            return Ok(false);
        }
        let quiet_until: Option<i64> = self
            .conn
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?1",
                params![QUIET_UNTIL],
                |r| r.get(0),
            )
            .optional()?;
        Ok(quiet_until.is_none_or(|until| now_secs >= until))
    }

    /// End the quiet day after a fresh install at once. For tests, which
    /// make their database just now.
    #[doc(hidden)]
    pub fn end_quiet(&self) -> Result<()> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", params![QUIET_UNTIL])?;
        Ok(())
    }

    /// The average internet upload of `program` in an hour it was online,
    /// over the days before `before_hour` (a unix hour). `None` with no
    /// earlier history.
    pub fn upload_per_active_hour(&self, program: &str, before_hour: i64) -> Result<Option<u64>> {
        let mut stmt = self.conn.prepare("SELECT id, path FROM apps")?;
        let ids = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
            .filter_map(|row| match row {
                Ok((id, path)) => (program_key(&path) == program).then(|| Ok(id.to_string())),
                Err(e) => Some(Err(e)),
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if ids.is_empty() {
            return Ok(None);
        }
        // The ids are numbers read from the table just above.
        let sql = format!(
            "SELECT COALESCE(SUM(up), 0), COUNT(DISTINCT hour) FROM traffic_hour
             WHERE hour >= ?1 AND hour < ?2 AND scope = 0 AND app_id IN ({})",
            ids.join(",")
        );
        let from = before_hour - UPLOAD_HISTORY_DAYS * DAY / HOUR;
        let (up, hours): (i64, i64) =
            self.conn.query_row(&sql, params![from, before_hour], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok((hours > 0).then(|| u64::try_from(up / hours).unwrap_or(0)))
    }

    /// Whether `program` has had an alert of `kind` since `since_secs`.
    pub fn alerted_since(&self, kind: AlertKind, program: &str, since_secs: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM alerts WHERE kind = ?1 AND program = ?2 AND at > ?3)",
            params![kind.code(), program, since_secs],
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
        self.conn.execute(
            "INSERT INTO alerts (at, kind, app, name, program, bytes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                now_secs,
                kind.code(),
                app,
                name,
                program_key(app),
                i64::try_from(bytes).unwrap_or(i64::MAX)
            ],
        )?;
        self.conn.execute(
            "DELETE FROM alerts WHERE id <= (SELECT MAX(id) FROM alerts) - ?1",
            params![MAX_ALERTS],
        )?;
        Ok(())
    }

    /// The newest alerts numbered above `after`, oldest first, and the number
    /// of the newest one there is (0 with none).
    pub fn alerts_after(&self, after: i64) -> Result<(Vec<Alert>, i64)> {
        let latest = self
            .conn
            .query_row("SELECT COALESCE(MAX(id), 0) FROM alerts", [], |r| r.get(0))?;
        let mut stmt = self.conn.prepare(
            "SELECT id, at, kind, app, name, bytes FROM alerts
             WHERE id > ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let mut alerts = stmt
            .query_map(params![after, MAX_ALERT_ROWS], |r| {
                Ok(Alert {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    kind: if r.get::<_, i64>(2)? == AlertKind::NewApp.code() {
                        AlertKind::NewApp
                    } else {
                        AlertKind::UnusualUpload
                    },
                    app: r.get(3)?,
                    name: r.get(4)?,
                    bytes: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        alerts.reverse();
        Ok((alerts, latest))
    }

    pub(crate) fn prune_alerts(&self, now_secs: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM alerts WHERE at < ?1",
            params![now_secs - ALERT_KEEP_DAYS * DAY],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scope, TrafficRow};

    const NOW: i64 = 1_800_000_000;
    /// Long after the quiet day of a database made by the test.
    const LATER: i64 = 4_000_000_000;

    fn moved<'a>(app: &'a str, scope: Scope, up: u64) -> TrafficRow<'a> {
        TrafficRow {
            app,
            app_name: "A",
            host: "example.com",
            kind: "HTTPS",
            scope,
            up,
            down: 1,
        }
    }

    #[test]
    fn a_new_version_folder_is_the_same_program() {
        for (path, key) in [
            (
                r"c:\users\u\appdata\local\discord\app-1.0.9163\discord.exe",
                r"c:\users\u\appdata\local\discord\app-*\discord.exe",
            ),
            (
                r"c:\program files\windowsapps\spotify_1.2.3.0_x64__zpdn\spotify.exe",
                r"c:\program files\windowsapps\spotify_*_x64__zpdn\spotify.exe",
            ),
            (r"c:\python312\python.exe", r"c:\python312\python.exe"),
            (r"c:\tools\7.z\tool-2.1.exe", r"c:\tools\7.z\tool-2.1.exe"),
            (r"c:\v2.\a.exe", r"c:\v2.\a.exe"),
            ("system", "system"),
        ] {
            assert_eq!(program_key(path), key, "{path}");
        }
    }

    #[test]
    fn a_program_is_new_once_and_quietly_on_a_fresh_install() {
        let s = Store::open_in_memory().unwrap();
        // The database was made just now.
        assert!(!s.note_program(r"c:\early.exe", NOW.min(0)).unwrap());
        assert!(!s.note_program(r"c:\early.exe", LATER).unwrap());
        assert!(s.note_program(r"c:\late.exe", LATER).unwrap());
        assert!(!s.note_program(r"c:\late.exe", LATER).unwrap());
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
        assert!(!s.note_program(r"c:\app-*\a.exe", NOW).unwrap());
        assert!(s.note_program(r"c:\lan.exe", NOW).unwrap());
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
    fn alerts_come_back_after_a_number_and_are_kept_within_bounds() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(s.alerts_after(0).unwrap(), (Vec::new(), 0));
        s.add_alert(NOW - 32 * DAY, AlertKind::NewApp, r"c:\old.exe", "Old", 0)
            .unwrap();
        s.add_alert(NOW, AlertKind::UnusualUpload, r"c:\up-1.0\a.exe", "A", 7)
            .unwrap();
        let (alerts, latest) = s.alerts_after(1).unwrap();
        assert_eq!(latest, 2);
        assert_eq!(
            alerts,
            [Alert {
                id: 2,
                at: NOW,
                kind: AlertKind::UnusualUpload,
                app: r"c:\up-1.0\a.exe".into(),
                name: "A".into(),
                bytes: 7,
            }]
        );
        let program = r"c:\up-*\a.exe";
        assert!(s
            .alerted_since(AlertKind::UnusualUpload, program, NOW - DAY)
            .unwrap());
        assert!(!s
            .alerted_since(AlertKind::NewApp, program, NOW - DAY)
            .unwrap());
        s.prune_alerts(NOW).unwrap();
        assert_eq!(s.alerts_after(0).unwrap().0.len(), 1);
        for _ in 0..MAX_ALERTS + 5 {
            s.add_alert(NOW, AlertKind::NewApp, r"c:\a.exe", "A", 0)
                .unwrap();
        }
        let (alerts, latest) = s.alerts_after(0).unwrap();
        assert_eq!(alerts.len() as i64, MAX_ALERT_ROWS);
        // The newest ones, oldest first.
        assert_eq!(alerts.last().unwrap().id, latest);
        assert!(alerts.windows(2).all(|w| w[0].id < w[1].id));
        let kept: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM alerts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, MAX_ALERTS);
    }
}
