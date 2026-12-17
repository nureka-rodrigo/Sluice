//! `sluiced`: the privileged background service. Owns capture, the rate
//! engine, the limiter and the history store; serves clients over IPC.
//!
//! Current state: captures per-process traffic, groups it into apps once a
//! second, and serves the snapshots over the IPC endpoint. Service
//! registration, limits and history come later.

mod apps;
mod peak;
mod selfstats;
mod server;

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use sluice_core::{AppInfo, AppResolver, Capture, Pid};
use sluice_ipc::transport::Listener;
use sluice_ipc::Snapshot;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

use crate::apps::AppTable;
use crate::peak::PeakTracker;
use crate::selfstats::SelfStats;

/// How long exit waits for blocking work after Ctrl+C.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        protocol = sluice_ipc::PROTOCOL_VERSION,
        "sluiced starting"
    );

    let result = match server::runtime() {
        Ok(runtime) => {
            let result = runtime.block_on(serve());
            // Stray blocking work must not hold up exit.
            runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);
            result
        }
        Err(e) => Err(anyhow::Error::new(e).context("could not start the async runtime")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sluiced: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<()> {
    // Bind first: the endpoint admits one daemon, so a second instance stops
    // here instead of restarting the first one's capture session.
    let listener = Listener::bind().map_err(bind_error)?;
    let (mut capture, mut resolver) = platform()?;

    let (snapshots, rx) = watch::channel(Snapshot {
        unix_ms: unix_ms(),
        ..Snapshot::default()
    });
    let server = tokio::spawn(server::run(listener, rx));

    let mut capture_ok = true;
    let mut table = AppTable::default();
    let mut deltas = Vec::new();
    let mut resolved: HashMap<Pid, AppInfo> = HashMap::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    // After a stall, carry on a second later instead of firing a burst.
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = Instant::now();
    let mut peaks = PeakTracker::default();
    let mut stats = SelfStats::new();

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                deltas.clear();
                if capture_ok {
                    if let Err(e) = capture.drain(&mut deltas) {
                        tracing::warn!(error = %e, "capture unavailable; rates stay at zero");
                        capture_ok = false;
                    }
                }
                let now = Instant::now();
                resolved.clear();
                for d in &deltas {
                    let info = resolved
                        .entry(d.pid)
                        .or_insert_with(|| resolver.resolve(d.pid));
                    table.record(info, d.pid, d.direction, d.bytes, now);
                }
                let ms = unix_ms();
                let mut snapshot = table.tick(tick_elapsed(now, last), now, ms);
                last = now;
                let (down, up) = snapshot.apps.iter().fold((0u64, 0u64), |(d, u), a| {
                    (d.saturating_add(a.rate.down_bps), u.saturating_add(a.rate.up_bps))
                });
                snapshot.peak_today = peaks.update(peak::today(ms), down, up, ms);
                snapshot.daemon = stats.sample(now);
                snapshots.send_replace(snapshot);
            }
            signal = &mut shutdown => {
                signal?;
                tracing::info!("shutting down");
                break;
            }
        }
    }

    server.abort();
    // Dropping the capture stops the ETW session.
    drop(capture);
    Ok(())
}

/// Wait for a request to stop: Ctrl+C, and on Windows also Ctrl+Break or
/// the console window closing (Windows waits for this handler, so the
/// capture is still dropped cleanly).
async fn shutdown_signal() -> Result<()> {
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_break, ctrl_close};
        let mut brk = ctrl_break().context("could not watch for Ctrl+Break")?;
        let mut close = ctrl_close().context("could not watch for the console closing")?;
        tokio::select! {
            r = tokio::signal::ctrl_c() => r.context("could not watch for Ctrl+C")?,
            _ = brk.recv() => {}
            _ = close.recv() => {}
        }
    }
    #[cfg(not(windows))]
    tokio::signal::ctrl_c()
        .await
        .context("could not watch for Ctrl+C")?;
    Ok(())
}

/// Why the endpoint could not be opened. On Windows the pipe is created
/// as its first instance, so "access denied" (the pipe exists) or "busy"
/// means another program, or another `sluiced`, holds it.
fn bind_error(e: std::io::Error) -> anyhow::Error {
    /// `ERROR_PIPE_BUSY`.
    #[cfg(windows)]
    const PIPE_BUSY: i32 = 231;
    #[cfg(windows)]
    if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(PIPE_BUSY) {
        return anyhow::anyhow!(
            "Sluice's connection is already in use by another program \
             (is another sluiced running?)"
        );
    }
    anyhow::Error::new(e).context("could not open the IPC endpoint")
}

/// Shortest window a tick rates over. A tick that comes microseconds after
/// the last (after a stall) would otherwise turn a few bytes into a huge
/// rate.
const MIN_ELAPSED: Duration = Duration::from_millis(250);

/// The window the tick at `now` rates over.
fn tick_elapsed(now: Instant, last: Instant) -> Duration {
    now.duration_since(last).max(MIN_ELAPSED)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

type Platform = (Box<dyn Capture>, Box<dyn AppResolver>);

#[cfg(windows)]
fn platform() -> Result<Platform> {
    Ok((
        Box::new(sluice_capture_win::EtwCapture::new()?),
        Box::new(sluice_capture_win::process::WinAppResolver::default()),
    ))
}

#[cfg(target_os = "linux")]
fn platform() -> Result<Platform> {
    Ok((
        Box::new(sluice_capture_linux::EbpfCapture::new()?),
        Box::new(sluice_capture_linux::process::ProcAppResolver::default()),
    ))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform() -> Result<Platform> {
    anyhow::bail!("unsupported operating system")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elapsed_is_floored_after_a_stall() {
        let last = Instant::now();
        assert_eq!(
            tick_elapsed(last + Duration::from_micros(10), last),
            MIN_ELAPSED
        );
        assert_eq!(
            tick_elapsed(last + Duration::from_secs(3), last),
            Duration::from_secs(3)
        );
    }

    #[cfg(windows)]
    #[test]
    fn pipe_taken_says_who_may_hold_it() {
        let taken = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(
            format!("{:#}", bind_error(taken)),
            "Sluice's connection is already in use by another program (is another sluiced running?)"
        );
    }

    #[test]
    fn other_bind_failures_keep_their_cause() {
        let other = std::io::Error::other("boom");
        assert_eq!(
            format!("{:#}", bind_error(other)),
            "could not open the IPC endpoint: boom"
        );
    }
}
