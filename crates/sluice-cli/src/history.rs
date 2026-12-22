//! `sluice history`: what has been used, as a table, CSV or JSON.

use std::process::ExitCode;

use clap::ValueEnum;
use sluice_ipc::{client, HistoryQuery, TrafficFilter, TrafficQuery};
use time::{OffsetDateTime, Time, UtcOffset};

use crate::top::format_bytes;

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
    /// How far back it reaches and the length of one row of `--by time`.
    fn spans(self) -> (i64, i64) {
        match self {
            Range::Hour => (HOUR, 60),
            Range::Day => (DAY, HOUR),
            Range::Week => (7 * DAY, DAY),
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

/// `value` as one CSV field. One that starts like a spreadsheet formula gets a
/// leading apostrophe, as in the app's export.
fn csv_field(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if safe.contains([',', '"', '\r', '\n']) {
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

/// A table of the first label of each row, which names it.
fn table(heading: &str, rows: &[Row]) -> String {
    let bytes = |n: i64| format_bytes(u64::try_from(n).unwrap_or(0));
    // Names come from programs and DNS: no control characters on a terminal.
    let name = |labels: &[String]| -> String {
        labels.first().map_or_else(String::new, |l| {
            l.chars().filter(|c| !c.is_control()).collect()
        })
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

pub async fn run(range: Range, by: By, output: Output) -> anyhow::Result<ExitCode> {
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    let (start, end, bucket_secs) = window(range, OffsetDateTime::now_utc().to_offset(offset));
    let utc_offset_secs = i64::from(offset.whole_seconds());

    let (headings, rows, json): (&[&str], Vec<Row>, String) = match by {
        By::Apps | By::Time => {
            let reply = client::query_history(&HistoryQuery {
                start,
                end,
                bucket_secs,
                utc_offset_secs,
                app: None,
            })
            .await?;
            if by == By::Apps {
                let rows = reply
                    .apps
                    .iter()
                    .map(|a| (vec![a.name.clone(), a.app.clone()], a.down, a.up))
                    .collect();
                (&["name", "app"], rows, serde_json::to_string(&reply.apps)?)
            } else {
                let rows = reply
                    .buckets
                    .iter()
                    .map(|b| (vec![when(b.start, bucket_secs, offset)], b.down, b.up))
                    .collect();
                (&["start"], rows, serde_json::to_string(&reply.buckets)?)
            }
        }
        By::Hosts | By::Types => {
            let reply = client::query_traffic(&TrafficQuery {
                start,
                end,
                bucket_secs,
                utc_offset_secs,
                filter: TrafficFilter::default(),
            })
            .await?;
            if by == By::Hosts {
                let rows = reply
                    .hosts
                    .iter()
                    .map(|h| (vec![h.host.clone(), h.top_app_name.clone()], h.down, h.up))
                    .collect();
                (
                    &["host", "top_app"],
                    rows,
                    serde_json::to_string(&reply.hosts)?,
                )
            } else {
                let rows = reply
                    .kinds
                    .iter()
                    .map(|k| (vec![k.kind.clone()], k.down, k.up))
                    .collect();
                (
                    &["traffic_type"],
                    rows,
                    serde_json::to_string(&reply.kinds)?,
                )
            }
        }
    };

    match output {
        Output::Json => println!("{json}"),
        Output::Csv => print!("{}", csv(headings, &rows)),
        Output::Table => {
            let heading = match by {
                By::Apps => "APP",
                By::Hosts => "HOST",
                By::Types => "TYPE",
                By::Time => "FROM",
            };
            print!("{}", table(heading, &rows));
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (start, _, _) = window(Range::Week, noon());
        assert_eq!(
            when(start, HOUR, noon().offset()),
            "2023-11-09 12:00",
            "today and the six days before it"
        );
        assert_eq!(when(start, DAY, noon().offset()), "2023-11-09");
    }

    #[test]
    fn a_name_cannot_become_a_formula_or_break_a_row() {
        let rows = vec![(vec!["=cmd".to_owned(), "a,\"b\"".to_owned()], 2, 1)];
        assert_eq!(
            csv(&["name", "app"], &rows),
            "name,app,down_bytes,up_bytes\r\n'=cmd,\"a,\"\"b\"\"\",2,1\r\n"
        );
    }

    #[test]
    fn the_table_names_each_row_without_control_characters() {
        let rows = vec![(vec!["a\x1b[2J".to_owned()], 1_500_000, 0)];
        let text = table("APP", &rows);
        assert!(text.starts_with("APP "));
        assert!(text.contains("a[2J") && text.contains("1.5 MB") && !text.contains('\x1b'));
    }
}
