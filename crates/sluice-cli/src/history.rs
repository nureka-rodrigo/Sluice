//! `sluice history`: what has been used, as a table, CSV or JSON.

use std::process::ExitCode;

use std::io::{self, Write};

use clap::ValueEnum;
use sluice_ipc::{client, HistoryBucket, TrafficFilter, TrafficHost, TrafficQuery};
use time::{OffsetDateTime, Time, UtcOffset};

use crate::top::{format_bytes, printable};

const HOUR: i64 = 3600;
const DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Range {
    #[value(name = "1h")]
    Hour,
    #[value(name = "24h")]
    Day,
    #[value(name = "7d")]
    Week,
    #[value(name = "30d")]
    Month,
    #[value(name = "1y")]
    Year,
}

impl Range {
    /// How far back it reaches and the bucket asked for, the same window as
    /// the app's range of that name.
    fn spans(self) -> (i64, i64) {
        match self {
            Range::Hour => (HOUR, 60),
            Range::Day => (DAY, HOUR),
            // Seven times 24 hours, not seven calendar days.
            Range::Week => (7 * DAY, HOUR / 2),
            Range::Month => (30 * DAY, DAY),
            Range::Year => (365 * DAY, DAY),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum By {
    Apps,
    Hosts,
    Types,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Table,
    Csv,
    Json,
}

/// The window of `range` ending `now`: start, end and bucket length. Whole
/// days start at the noon of the first one, so that a clock change cannot
/// move the start onto another date.
fn window(range: Range, now: OffsetDateTime) -> (i64, i64, i64) {
    let (seconds, bucket) = range.spans();
    let end = now.unix_timestamp();
    let start = if bucket >= DAY {
        let first = now - time::Duration::seconds(seconds - DAY);
        first.replace_time(Time::MIDNIGHT).unix_timestamp() + DAY / 2
    } else {
        (end - seconds).div_euclid(bucket) * bucket
    };
    (start, end, bucket)
}

/// One row: the labels, then bytes down and up.
type Row = (Vec<String>, i64, i64);

/// `value` as one CSV field, without control characters. One that starts like
/// a spreadsheet formula gets a leading apostrophe, as in the app's export.
fn csv_field(value: &str) -> String {
    let value = printable(value);
    let safe = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value
    };
    if safe.contains([',', '"']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

fn csv(headings: &[&str], rows: &[Row]) -> String {
    let mut out = format!("{},down_bytes,up_bytes\r\n", headings.join(","));
    for (labels, down, up) in rows {
        let labels: Vec<String> = labels.iter().map(|l| csv_field(l)).collect();
        out.push_str(&format!("{},{down},{up}\r\n", labels.join(",")));
    }
    out
}

/// A table of one label of each row, the one at `named`.
fn table(heading: &str, named: usize, rows: &[Row]) -> String {
    let bytes = |n: i64| format_bytes(u64::try_from(n).unwrap_or(0));
    // Names come from programs and DNS: no control characters on a terminal.
    let name = |labels: &[String]| -> String {
        labels.get(named).map_or_else(String::new, |l| printable(l))
    };
    let width = rows
        .iter()
        .map(|(labels, ..)| name(labels).chars().count())
        .chain([heading.len()])
        .max()
        .unwrap_or(0)
        .min(48);
    let mut out = format!("{heading:<width$} {:>10} {:>10}\n", "DOWN", "UP");
    for (labels, down, up) in rows {
        let label: String = name(labels).chars().take(width).collect();
        out.push_str(&format!(
            "{label:<width$} {:>10} {:>10}\n",
            bytes(*down),
            bytes(*up)
        ));
    }
    out
}

/// A bucket's local start, with the time of day only below a day.
fn when(unix: i64, bucket: i64, offset: UtcOffset) -> String {
    let Ok(at) = OffsetDateTime::from_unix_timestamp(unix) else {
        return unix.to_string();
    };
    let at = at.to_offset(offset);
    let date = format!(
        "{:04}-{:02}-{:02}",
        at.year(),
        u8::from(at.month()),
        at.day()
    );
    if bucket >= DAY {
        date
    } else {
        format!("{date} {:02}:{:02}", at.hour(), at.minute())
    }
}

/// Buckets added up into local days, for `--by time` on a range of days. The
/// first day of a week is a part of one.
fn by_day(buckets: &[HistoryBucket], offset: impl Fn(i64) -> UtcOffset) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for b in buckets {
        let day = when(b.start, DAY, offset(b.start));
        match rows.last_mut() {
            Some((labels, down, up)) if labels[0] == day => {
                *down += b.down;
                *up += b.up;
            }
            _ => rows.push((vec![day], b.down, b.up)),
        }
    }
    rows
}

/// Write `text` out. A reader that went away, as `head` does, is not an error.
fn emit(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

pub async fn run(range: Range, by: By, output: Output) -> anyhow::Result<ExitCode> {
    let offset = UtcOffset::current_local_offset().unwrap_or_else(|e| {
        eprintln!("sluice: warning: {e}. Times and days are in UTC.");
        UtcOffset::UTC
    });
    let (start, end, bucket_secs) = window(range, OffsetDateTime::now_utc().to_offset(offset));
    // The same request as the Traffic screen, so the figures match it and
    // include the minute still being counted.
    let reply = client::query_traffic(&TrafficQuery {
        start,
        end,
        bucket_secs,
        utc_offset_secs: i64::from(offset.whole_seconds()),
        filter: TrafficFilter::default(),
    })
    .await?;
    // Each hour gets the offset it had: a clock change can fall in the range.
    let offset_at = |unix: i64| {
        OffsetDateTime::from_unix_timestamp(unix)
            .ok()
            .and_then(|at| UtcOffset::local_offset_at(at).ok())
            .unwrap_or(offset)
    };

    let (heading, headings, rows, json): (&str, &[&str], Vec<Row>, String) = match by {
        By::Apps => {
            let rows = reply
                .apps
                .iter()
                .map(|a| (vec![a.app.clone(), a.name.clone()], a.down, a.up))
                .collect();
            let json = serde_json::to_string(&reply.apps)?;
            ("APP", &["app", "name"], rows, json)
        }
        By::Hosts => {
            let rows = reply
                .hosts
                .iter()
                .map(|h| (vec![h.host.clone(), h.top_app_name.clone()], h.down, h.up))
                .collect();
            let json = serde_json::to_string(&hosts_json(&reply.hosts))?;
            ("HOST", &["host", "top_app"], rows, json)
        }
        By::Types => {
            let rows = reply
                .kinds
                .iter()
                .map(|k| (vec![k.kind.clone()], k.down, k.up))
                .collect();
            let json = serde_json::to_string(&reply.kinds)?;
            ("TYPE", &["traffic_type"], rows, json)
        }
        By::Time => {
            let day_rows = matches!(range, Range::Week | Range::Month | Range::Year);
            let rows: Vec<Row> = if day_rows && reply.bucket_secs < DAY {
                by_day(&reply.buckets, offset_at)
            } else {
                reply
                    .buckets
                    .iter()
                    .map(|b| {
                        let at = if reply.bucket_secs < DAY {
                            offset_at(b.start)
                        } else {
                            // Day buckets start as the query's offset has it.
                            offset
                        };
                        (vec![when(b.start, reply.bucket_secs, at)], b.down, b.up)
                    })
                    .collect()
            };
            let buckets: Vec<_> = rows
                .iter()
                .map(|(labels, down, up)| {
                    serde_json::json!({ "start": labels[0], "down": down, "up": up })
                })
                .collect();
            ("FROM", &["start"], rows, serde_json::to_string(&buckets)?)
        }
    };

    let text = match output {
        Output::Json => format!("{json}\n"),
        Output::Csv => csv(headings, &rows),
        // An app is named by its name, not its path.
        Output::Table => table(heading, usize::from(by == By::Apps), &rows),
    };
    emit(&text)?;
    Ok(ExitCode::SUCCESS)
}

/// Hosts as scripts know them. Their addresses are for the app's map.
fn hosts_json(hosts: &[TrafficHost]) -> Vec<serde_json::Value> {
    hosts
        .iter()
        .map(|h| {
            serde_json::json!({
                "host": h.host,
                "top_app": h.top_app,
                "top_app_name": h.top_app_name,
                "up": h.up,
                "down": h.down,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_go_out_without_their_address() {
        let host = TrafficHost {
            host: "cdn.example.com".into(),
            ip: Some("203.0.113.9".parse().unwrap()),
            scope: Some(sluice_ipc::Scope::Internet),
            top_app: "a.exe".into(),
            top_app_name: "A".into(),
            up: 1,
            down: 2,
        };
        assert_eq!(
            hosts_json(&[host]),
            [serde_json::json!({
                "host": "cdn.example.com", "top_app": "a.exe", "top_app_name": "A", "up": 1, "down": 2
            })]
        );
    }

    fn noon() -> OffsetDateTime {
        // 2023-11-15 12:00:00 at +05:30.
        OffsetDateTime::from_unix_timestamp(1_700_029_800)
            .unwrap()
            .to_offset(UtcOffset::from_hms(5, 30, 0).unwrap())
    }

    #[test]
    fn a_short_window_starts_on_a_whole_bucket() {
        let (start, end, bucket) = window(Range::Day, noon());
        assert_eq!((end, bucket), (1_700_029_800, HOUR));
        assert_eq!(start % HOUR, 0);
        assert!(end - start >= DAY && end - start < DAY + HOUR);
    }

    #[test]
    fn whole_days_start_at_the_noon_of_the_first() {
        let (start, _, _) = window(Range::Month, noon());
        assert_eq!(
            when(start, HOUR, noon().offset()),
            "2023-10-17 12:00",
            "today and the 29 days before it"
        );
        // A week is seven times 24 hours back, as in the app.
        let (start, end, bucket) = window(Range::Week, noon());
        assert_eq!((end - start, bucket), (7 * DAY, HOUR / 2));
    }

    #[test]
    fn buckets_of_one_local_day_are_added_up() {
        let at = |start| HistoryBucket {
            start,
            down: 2,
            up: 1,
        };
        // 23:00 and 00:00 local, then 01:00.
        let midnight = 1_700_073_000;
        let rows = by_day(
            &[at(midnight - HOUR), at(midnight), at(midnight + HOUR)],
            |_| noon().offset(),
        );
        assert_eq!(
            rows,
            vec![
                (vec!["2023-11-15".to_owned()], 2, 1),
                (vec!["2023-11-16".to_owned()], 4, 2),
            ]
        );
    }

    #[test]
    fn a_name_cannot_become_a_formula_or_break_a_row() {
        let rows = vec![(vec!["=cmd\x1b\n".to_owned(), "a,\"b\"".to_owned()], 2, 1)];
        assert_eq!(
            csv(&["app", "name"], &rows),
            "app,name,down_bytes,up_bytes\r\n'=cmd??,\"a,\"\"b\"\"\",2,1\r\n"
        );
    }

    #[test]
    fn the_table_names_each_row_without_control_characters() {
        let rows = vec![(vec!["a\x1b[2J".to_owned()], 1_500_000, 0)];
        let text = table("APP", 0, &rows);
        assert!(text.starts_with("APP "));
        assert!(text.contains("a?[2J") && text.contains("1.5 MB") && !text.contains('\x1b'));
    }
}
