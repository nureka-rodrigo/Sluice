//! Watching each closed minute for what is worth an alert: a program online
//! for the first time, or an app uploading far more than it usually does.

use std::collections::{HashMap, VecDeque};

use sluice_store::{program_key, AlertKind, Scope, Store};

use crate::traffic::ClosedTraffic;

/// The span an unusual upload is judged over.
const WINDOW_MINUTES: i64 = 10;
/// Less than this in the span is never unusual.
const UPLOAD_MIN_BYTES: u64 = 100_000_000;
/// Unusual is this many times the average of an hour online.
const UPLOAD_FACTOR: u64 = 5;

/// What the minutes so far have shown. A restart forgets it, so an upload
/// split by one can go untold.
#[derive(Default)]
pub struct Watch {
    /// Upload off the local network of each program, by minute, over the last few.
    uploads: HashMap<String, VecDeque<(i64, u64)>>,
    /// Each program's usual upload as of `usual_hour`: it changes only with
    /// the hour, and reading it takes work.
    usual: HashMap<String, Option<u64>>,
    usual_hour: i64,
}

/// One program's traffic off the local network in one minute.
struct Seen<'a> {
    app: &'a str,
    name: &'a str,
    up: u64,
    /// Some of it went to an internet address.
    internet: bool,
}

impl Watch {
    /// Look at a minute that has been stored. A failure for one program is
    /// logged and does not stop the rest. Returns the programs that are new.
    pub fn look(&mut self, store: &Store, closed: &ClosedTraffic, now_secs: i64) -> Vec<String> {
        let mut new = Vec::new();
        let mut online: HashMap<String, Seen<'_>> = HashMap::new();
        for row in &closed.rows {
            // Windows itself, and traffic no program could be put to.
            let app = row.app.0.as_str();
            if row.scope == Scope::Local
                || (row.up == 0 && row.down == 0)
                || app == "system"
                || app == "unknown"
            {
                continue;
            }
            let seen = online.entry(program_key(app)).or_insert(Seen {
                app,
                name: &row.name,
                up: 0,
                internet: false,
            });
            // Bytes with no address count as upload, as against a data plan,
            // but do not make a program one that is on the internet.
            seen.up = seen.up.saturating_add(row.up);
            seen.internet |= row.scope == Scope::Internet;
        }

        let first = closed.minute - (WINDOW_MINUTES - 1);
        self.uploads.retain(|_, minutes| {
            minutes.retain(|&(minute, _)| minute >= first);
            !minutes.is_empty()
        });
        // Only hours wholly before the span count as usual.
        let before_hour = first * 60 / 3600;
        if self.usual_hour != before_hour {
            self.usual_hour = before_hour;
            self.usual.clear();
        }

        for (program, seen) in online {
            if seen.internet {
                match store.saw_online(seen.app, seen.name, now_secs) {
                    Ok(true) => new.push(seen.app.to_owned()),
                    Ok(false) => {}
                    Err(e) => tracing::warn!(error = %e, "could not check for a new app"),
                }
            }
            if seen.up == 0 {
                continue;
            }
            let minutes = self.uploads.entry(program.clone()).or_default();
            minutes.push_back((closed.minute, seen.up));
            let sent = minutes
                .iter()
                .fold(0u64, |n, &(_, up)| n.saturating_add(up));
            if sent >= UPLOAD_MIN_BYTES {
                if let Err(e) = self.judge(store, &program, &seen, sent, now_secs) {
                    tracing::warn!(error = %e, "could not check an upload");
                }
            }
        }
        new
    }

    /// Raise an alert if `sent` is far above what `program` usually sends.
    fn judge(
        &mut self,
        store: &Store,
        program: &str,
        seen: &Seen<'_>,
        sent: u64,
        now_secs: i64,
    ) -> sluice_store::Result<()> {
        if store.alerted_today(AlertKind::UnusualUpload, program, now_secs)? {
            return Ok(());
        }
        let usual = match self.usual.get(program) {
            Some(&usual) => usual,
            None => {
                let usual = store.upload_per_active_hour(program, self.usual_hour)?;
                self.usual.insert(program.to_owned(), usual);
                usual
            }
        };
        if usual.is_some_and(|usual| sent >= usual.saturating_mul(UPLOAD_FACTOR)) {
            store.add_alert(
                now_secs,
                AlertKind::UnusualUpload,
                seen.app,
                seen.name,
                sent,
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traffic::TrafficEntry;
    use sluice_core::AppId;
    use sluice_store::TrafficRow;

    /// Long after the quiet day of a database made by the test.
    const NOW: i64 = 4_000_000_000;
    const MINUTE: i64 = NOW / 60;
    const MB: u64 = 1_000_000;
    const DAY: i64 = 86_400;

    fn entry(app: &str, scope: Scope, up: u64) -> TrafficEntry {
        TrafficEntry {
            app: AppId(app.into()),
            name: "A".into(),
            host: "example.com".into(),
            kind: "HTTPS",
            scope,
            up,
            down: 1,
        }
    }

    fn minute(n: i64, rows: Vec<TrafficEntry>) -> ClosedTraffic {
        ClosedTraffic {
            minute: MINUTE + n,
            rows,
        }
    }

    fn uploads(store: &Store) -> Vec<(AlertKind, String, u64)> {
        kinds(store)
            .into_iter()
            .filter(|a| a.0 == AlertKind::UnusualUpload)
            .collect()
    }

    fn kinds(store: &Store) -> Vec<(AlertKind, String, u64)> {
        let (alerts, _) = store.alerts_after(0).unwrap();
        alerts
            .into_iter()
            .map(|a| (a.kind, a.app, a.bytes))
            .collect()
    }

    /// `app` has averaged `up` bytes in an hour online before today.
    fn history(store: &mut Store, app: &str, up: u64) {
        let row = TrafficRow {
            app,
            app_name: "A",
            host: "example.com",
            kind: "HTTPS",
            scope: sluice_store::Scope::Internet,
            up,
            down: 0,
        };
        store.add_traffic_batch(NOW - DAY, 0, &[row]).unwrap();
        store.saw_online(app, "A", NOW - DAY).unwrap();
    }

    #[test]
    fn a_program_first_online_is_told_once() {
        let store = Store::open_in_memory().unwrap();
        let mut watch = Watch::default();
        let rows = |app| {
            vec![
                entry(app, Scope::Internet, 1),
                entry("system", Scope::Internet, 1),
                entry("unknown", Scope::Internet, 1),
                entry(r"c:\lan.exe", Scope::Local, 1),
            ]
        };
        watch.look(&store, &minute(0, rows(r"c:\app-1.0.1\a.exe")), NOW);
        watch.look(&store, &minute(1, rows(r"c:\app-1.0.2\a.exe")), NOW);
        assert_eq!(
            kinds(&store),
            [(AlertKind::NewApp, r"c:\app-1.0.1\a.exe".to_string(), 0)]
        );
    }

    #[test]
    fn a_large_upload_above_the_usual_is_told_once_a_day() {
        let mut store = Store::open_in_memory().unwrap();
        history(&mut store, r"c:\a.exe", 20 * MB);
        let mut watch = Watch::default();
        let mut send = |store: &Store, n, up| {
            let rows = vec![entry(r"c:\a.exe", Scope::Internet, up)];
            watch.look(store, &minute(n, rows), NOW + n * 60);
        };
        send(&store, 0, 60 * MB);
        assert!(uploads(&store).is_empty(), "under 100 MB");
        send(&store, 1, 60 * MB);
        assert_eq!(
            uploads(&store),
            [(AlertKind::UnusualUpload, r"c:\a.exe".to_string(), 120 * MB)]
        );
        send(&store, 2, 500 * MB);
        assert_eq!(uploads(&store).len(), 1, "once a day");
    }

    #[test]
    fn usual_old_or_unknown_uploads_are_not_told() {
        let mut store = Store::open_in_memory().unwrap();
        // Usually sends a lot: 500 MB is not five times that.
        history(&mut store, r"c:\backup.exe", 200 * MB);
        history(&mut store, r"c:\slow.exe", MB);
        store.saw_online(r"c:\fresh.exe", "A", NOW).unwrap();
        let mut watch = Watch::default();
        let mut send = |store: &Store, n, app, up| {
            let rows = vec![entry(app, Scope::Internet, up)];
            watch.look(store, &minute(n, rows), NOW + n * 60);
        };
        send(&store, 0, r"c:\backup.exe", 500 * MB);
        send(&store, 0, r"c:\fresh.exe", 500 * MB);
        // 60 MB twice, more than ten minutes apart.
        send(&store, 1, r"c:\slow.exe", 60 * MB);
        send(&store, 11, r"c:\slow.exe", 60 * MB);
        assert!(uploads(&store).is_empty(), "{:?}", uploads(&store));
    }
}
