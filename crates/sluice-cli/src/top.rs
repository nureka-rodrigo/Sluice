//! `sluice top`: a live per-app table, or one JSON line per snapshot.

use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

use sluice_ipc::client::{self, ClientError};
use sluice_ipc::{AppStat, Snapshot};

use crate::console;

/// Retry delay while the daemon is down.
const RETRY: Duration = Duration::from_secs(2);
/// Narrowest layout we draw; a smaller terminal just wraps.
const MIN_WIDTH: usize = 40;
const DOWN_W: usize = 11;
const UP_W: usize = 11;
const TOTAL_W: usize = 9;
/// Three single-space gaps between the four columns.
const FIXED_W: usize = DOWN_W + UP_W + TOTAL_W + 3;

const CLEAR: &str = "\x1b[H\x1b[2J";
const BLUE: &str = "\x1b[38;5;75m";
const ORANGE: &str = "\x1b[38;5;214m";
const RESET: &str = "\x1b[0m";

const BYTE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
const BIT_UNITS: [&str; 5] = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];

/// Scale `value` by 1000 into the largest fitting unit. 0 decimals for the
/// smallest unit or a value of at least 100, otherwise 1. Same rule as
/// `app/src/format.ts`.
fn scale(mut value: f64, units: &[&str; 5]) -> String {
    let mut unit = 0;
    while value >= 1000.0 && unit < units.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let digits: i32 = if unit == 0 || value >= 100.0 { 0 } else { 1 };
    // `toFixed` rounds an exact tie up; `{:.1}` rounds it to even. Only a
    // value that is exactly a tie (the product is exact and ends in .5) is
    // moved; near-ties such as 1.15, stored just below, format as before.
    let factor = 10f64.powi(digits);
    let scaled = value * factor;
    let exact = value.mul_add(factor, -scaled) == 0.0;
    let value = if exact && scaled.fract() == 0.5 {
        scaled.ceil() / factor
    } else {
        value
    };
    format!("{value:.digits$} {}", units[unit], digits = digits as usize)
}

/// Human-readable byte count, base 1000.
pub fn format_bytes(bytes: u64) -> String {
    scale(bytes as f64, &BYTE_UNITS)
}

/// Human-readable rate in bits per second, base 1000. The bits are computed
/// in `f64`, so `u64::MAX` cannot overflow.
pub fn format_rate(bytes_per_sec: u64) -> String {
    scale(bytes_per_sec as f64 * 8.0, &BIT_UNITS)
}

/// Draw `snapshot` as a table at most `width` characters wide.
pub fn render(snapshot: &Snapshot, width: usize, color: bool) -> String {
    let width = width.max(MIN_WIDTH);
    let name_w = width - FIXED_W;

    let down: u64 = snapshot.apps.iter().map(|a| a.rate.down_bps).sum();
    let up: u64 = snapshot.apps.iter().map(|a| a.rate.up_bps).sum();
    let count = snapshot.apps.len();

    let mut out = String::new();
    out.push_str(&format!(
        "{count} {}  {} {}  {} {}\n",
        if count == 1 { "app" } else { "apps" },
        paint("\u{2193}", BLUE, color),
        paint(&format_rate(down), BLUE, color),
        paint("\u{2191}", ORANGE, color),
        paint(&format_rate(up), ORANGE, color),
    ));
    out.push_str(&format!(
        "{:<name_w$} {:>DOWN_W$} {:>UP_W$} {:>TOTAL_W$}\n",
        "App", "Down", "Up", "Total"
    ));

    if snapshot.apps.is_empty() {
        out.push_str("no network activity\n");
        return out;
    }

    let mut apps: Vec<&AppStat> = snapshot.apps.iter().collect();
    apps.sort_by(|a, b| {
        let busy = |s: &AppStat| s.rate.down_bps + s.rate.up_bps;
        busy(b)
            .cmp(&busy(a))
            .then_with(|| (b.total.down + b.total.up).cmp(&(a.total.down + a.total.up)))
            .then_with(|| a.name.cmp(&b.name))
    });
    for app in apps {
        let total = format_bytes(app.total.down.saturating_add(app.total.up));
        out.push_str(&format!(
            "{} {} {} {total:>TOTAL_W$}\n",
            pad_right(&fit(&app.name, name_w), name_w),
            paint(
                &format!("{:>DOWN_W$}", format_rate(app.rate.down_bps)),
                BLUE,
                color
            ),
            paint(
                &format!("{:>UP_W$}", format_rate(app.rate.up_bps)),
                ORANGE,
                color
            ),
        ));
    }
    out
}

fn paint(text: &str, code: &str, color: bool) -> String {
    if color {
        format!("{code}{text}{RESET}")
    } else {
        text.to_owned()
    }
}

/// Replace control characters: text from the daemon (an executable name,
/// an error message) must not drive the terminal.
pub(crate) fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

/// [`printable`], then shorten to `width` characters with a trailing `…`.
fn fit(name: &str, width: usize) -> String {
    let clean: Vec<char> = printable(name).chars().collect();
    if clean.len() <= width {
        clean.into_iter().collect()
    } else {
        let mut s: String = clean[..width.saturating_sub(1)].iter().collect();
        s.push('\u{2026}');
        s
    }
}

/// Pad with spaces to `width` characters (not bytes).
fn pad_right(text: &str, width: usize) -> String {
    let len = text.chars().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(len)))
}

/// What an interactive session does after a client error.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Show the message, wait, try again.
    Retry(String),
    /// Show the message and exit with status 1.
    Exit(String),
}

fn interactive_next(error: &ClientError) -> Next {
    match error {
        ClientError::VersionMismatch { .. } => Next::Exit(error_text(error)),
        ClientError::NotRunning | ClientError::Disconnected => {
            Next::Retry(error_text(&ClientError::NotRunning))
        }
        ClientError::Untrusted | ClientError::Rejected(_) | ClientError::Frame(_) => {
            Next::Retry(error_text(error))
        }
    }
}

/// An error as shown to the user. It may carry daemon text (a rejection
/// message, a version), which must not drive the terminal either.
fn error_text(error: &ClientError) -> String {
    printable(&error.to_string())
}

/// Run `sluice top`. Ctrl+C ends it cleanly.
pub async fn run(json: bool) -> ExitCode {
    // Dropping the whole future on Ctrl+C is fine: nothing needs cleanup
    // and `Subscription::next` must not be raced against anything else.
    tokio::select! {
        code = async { if json { run_json().await } else { run_interactive().await } } => code,
        _ = tokio::signal::ctrl_c() => ExitCode::SUCCESS,
    }
}

async fn run_json() -> ExitCode {
    match stream_json().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", error_text(&e));
            ExitCode::FAILURE
        }
    }
}

async fn stream_json() -> Result<(), ClientError> {
    let mut sub = client::subscribe().await?;
    loop {
        let snapshot = sub.next().await?;
        let line = serde_json::to_string(&snapshot).expect("a snapshot always serialises");
        let mut out = io::stdout().lock();
        // A closed pipe (`sluice top --json | head`) ends the stream.
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            return Ok(());
        }
    }
}

async fn run_interactive() -> ExitCode {
    let vt = console::enable_vt();
    let color = vt && std::env::var_os("NO_COLOR").is_none();
    loop {
        let error = match client::subscribe().await {
            Ok(mut sub) => loop {
                match sub.next().await {
                    Ok(snapshot) => {
                        let width = console::width().unwrap_or(80);
                        draw(vt, &render(&snapshot, width, color));
                    }
                    Err(e) => break e,
                }
            },
            Err(e) => e,
        };
        match interactive_next(&error) {
            Next::Exit(message) => {
                draw(vt, &format!("{message}\n"));
                return ExitCode::FAILURE;
            }
            Next::Retry(message) => {
                draw(vt, &format!("{message}\n"));
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}

/// Replace the screen contents with `text` (when the console takes VT).
fn draw(vt: bool, text: &str) {
    let mut out = io::stdout().lock();
    if vt {
        let _ = out.write_all(CLEAR.as_bytes());
    }
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::{AppId, Counter, Rate};

    fn app(name: &str, down_bps: u64, up_bps: u64, down: u64, up: u64) -> AppStat {
        AppStat {
            app: AppId(format!(r"C:\apps\{name}.exe")),
            name: name.to_owned(),
            pids: vec![1],
            rate: Rate { up_bps, down_bps },
            total: Counter { up, down },
        }
    }

    fn snapshot(apps: Vec<AppStat>) -> Snapshot {
        Snapshot {
            unix_ms: 0,
            apps,
            ..Snapshot::default()
        }
    }

    #[test]
    fn format_bytes_matches_ts() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1000), "1.0 KB");
        assert_eq!(format_bytes(123_456), "123 KB");
        assert_eq!(format_bytes(12_400_000), "12.4 MB");
        // Ties round half up, like `toFixed` in the app (not half to even).
        assert_eq!(format_bytes(1_250_000), "1.3 MB");
        // Near-ties are not ties: 1.15 is stored just below, as `toFixed` sees it.
        assert_eq!(format_bytes(1150), "1.1 KB");
        assert_eq!(format_bytes(1450), "1.4 KB");
        assert_eq!(format_bytes(2050), "2.0 KB");
        assert_eq!(format_bytes(u64::MAX), "18446744 TB");
    }

    #[test]
    fn format_rate_bits() {
        assert_eq!(format_rate(0), "0 bps");
        assert_eq!(format_rate(124), "992 bps");
        assert_eq!(format_rate(125), "1.0 Kbps");
        assert_eq!(format_rate(12_400), "99.2 Kbps");
        assert_eq!(format_rate(12_500), "100 Kbps");
        assert_eq!(format_rate(1_550_000), "12.4 Mbps");
        assert_eq!(format_rate(156_250), "1.3 Mbps");
        assert_eq!(format_rate(125_000_000), "1.0 Gbps");
        assert_eq!(format_rate(u64::MAX), "147573953 Tbps");
    }

    #[test]
    fn render_golden() {
        let snap = snapshot(vec![
            app("firefox", 12_400_000, 300_000, 900_000_000, 50_000_000),
            app("Discord", 5_000, 1_200, 4_000_000, 1_000_000),
        ]);
        let expected = "\
2 apps  \u{2193} 99.2 Mbps  \u{2191} 2.4 Mbps
App                               Down          Up     Total
firefox                      99.2 Mbps    2.4 Mbps    950 MB
Discord                      40.0 Kbps    9.6 Kbps    5.0 MB
";
        assert_eq!(render(&snap, 60, false), expected);
        for line in expected.lines().skip(1) {
            assert_eq!(line.chars().count(), 60, "{line:?}");
        }
    }

    #[test]
    fn render_colours_down_blue_and_up_orange() {
        let snap = snapshot(vec![app("a", 1000, 2000, 0, 0)]);
        let out = render(&snap, 60, true);
        assert!(out.contains("\x1b[38;5;75m"), "{out:?}");
        assert!(out.contains("\x1b[38;5;214m"), "{out:?}");
        // Colour wraps padded cells, so stripping it leaves the plain layout.
        let mut plain = out.clone();
        for code in [BLUE, ORANGE, RESET] {
            plain = plain.replace(code, "");
        }
        assert_eq!(plain, render(&snap, 60, false));
    }

    #[test]
    fn render_truncates_long_names() {
        let long = "Diskörd-with-a-really-long-executable-name-that-cannot-fit";
        let snap = snapshot(vec![app(long, 1, 1, 1, 1)]);
        let out = render(&snap, 40, false);
        let row = out.lines().nth(2).unwrap();
        assert!(row.starts_with("Diskö\u{2026} "), "{row:?}");
        for line in out.lines().skip(1) {
            assert_eq!(line.chars().count(), 40, "{line:?}");
        }
        // Below the minimum, the layout stays at 40.
        assert_eq!(render(&snap, 10, false), out);
    }

    #[test]
    fn render_replaces_control_characters() {
        let snap = snapshot(vec![app("a\x1b[2Jb", 1, 1, 1, 1)]);
        assert!(!render(&snap, 60, false).contains('\x1b'));
    }

    #[test]
    fn render_empty_snapshot() {
        let out = render(&snapshot(vec![]), 60, false);
        assert!(out.contains("no network activity"), "{out}");
        assert!(out.starts_with("0 apps"), "{out}");
    }

    /// Text from the daemon must not drive the terminal either.
    #[test]
    fn daemon_text_in_errors_is_filtered() {
        let rejected = ClientError::Rejected("a\x1b[2Jb".into());
        let mismatch = ClientError::VersionMismatch {
            daemon_version: "9\x1b]0;x\x07".into(),
            daemon_protocol: 7,
        };
        for error in [rejected, mismatch] {
            let shown = error_text(&error);
            assert!(!shown.chars().any(char::is_control), "{shown:?}");
            match interactive_next(&error) {
                Next::Retry(m) | Next::Exit(m) => assert_eq!(m, shown),
            }
        }
    }

    #[test]
    fn interactive_retries_all_but_version_mismatch() {
        let not_running = ClientError::NotRunning.to_string();
        assert_eq!(
            interactive_next(&ClientError::NotRunning),
            Next::Retry(not_running.clone())
        );
        assert_eq!(
            interactive_next(&ClientError::Disconnected),
            Next::Retry(not_running)
        );
        assert_eq!(
            interactive_next(&ClientError::Rejected("nope".into())),
            Next::Retry(ClientError::Rejected("nope".into()).to_string())
        );
        assert_eq!(
            interactive_next(&ClientError::Untrusted),
            Next::Retry(ClientError::Untrusted.to_string())
        );
        let mismatch = ClientError::VersionMismatch {
            daemon_version: "9.9.9".into(),
            daemon_protocol: 7,
        };
        match interactive_next(&mismatch) {
            Next::Exit(m) => assert!(m.contains("service 9.9.9 (protocol 7)"), "{m}"),
            other => panic!("expected exit, got {other:?}"),
        }
    }
}
