//! `sluiced`: the privileged background service. Owns capture, the rate
//! engine, the limiter and the history store; serves clients over IPC.
//!
//! Current state: captures per-process traffic, groups it into apps once a
//! second, serves the snapshots over the IPC endpoint, keeps a per-minute
//! usage history on disk and blocks apps the user chose (`limits.rs`). It
//! runs in a console, as a Windows service (`service.rs`) or under systemd
//! (`systemd.rs`).

mod alerts;
mod apps;
mod cli;
mod connections;
mod datadir;
mod history;
mod installpath;
#[cfg(any(windows, target_os = "linux"))]
mod limitcmd;
mod limits;
#[cfg(unix)]
mod localtime;
mod logfile;
mod peak;
mod rates;
mod recent;
mod selfstats;
mod server;
#[cfg(windows)]
mod service;
mod sysconf;
#[cfg(target_os = "linux")]
mod systemd;
#[cfg(test)]
mod testutil;
mod traffic;

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use sluice_core::{AppInfo, AppResolver, Capture, ConnectionSource, FlowDelta, Pid};
use sluice_ipc::transport::Listener;
use sluice_ipc::{ConnectionsFrame, Snapshot};
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

use crate::apps::AppTable;
use crate::connections::{ConnectionTracker, TableCache, FLOW_BUFFER};
use crate::history::History;
use crate::limits::Limits;
use crate::peak::PeakTracker;
use crate::selfstats::SelfStats;

/// How long exit waits for blocking work after Ctrl+C.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// How often the live chart is saved, in one-second ticks. A crash loses at
/// most this much of it.
const SAVE_RECENT_EVERY_TICKS: u64 = 30;

fn main() -> ExitCode {
    match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Command::Console) => {}
        // Logging is set up inside, once the service manager is talking to
        // us: a console run must not touch the data folder.
        Ok(cli::Command::Service) => return service_mode(),
        Ok(command) => return manage(command),
        Err(e) => {
            eprintln!("sluiced: {e}");
            return ExitCode::from(cli::EXIT_USAGE);
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(env_filter())
        .init();
    log_start();

    match run_until(shutdown_signal(), || {}) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("sluiced: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// [`serve`] in a runtime of its own.
fn run_until<S>(shutdown: S, on_ready: impl FnOnce()) -> Result<()>
where
    S: std::future::Future<Output = Result<()>>,
{
    let runtime = server::runtime().context("could not start the async runtime")?;
    let result = runtime.block_on(serve(shutdown, on_ready));
    // Stray blocking work must not hold up exit.
    runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);
    result
}

fn env_filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

fn log_start() {
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        protocol = sluice_ipc::PROTOCOL_VERSION,
        "sluiced starting"
    );
}

/// Run under the service manager (the registered command line).
#[cfg(windows)]
fn service_mode() -> ExitCode {
    ExitCode::from(service::run_as_service())
}

/// Run under systemd (the unit's command line).
#[cfg(target_os = "linux")]
fn service_mode() -> ExitCode {
    ExitCode::from(systemd::run_as_service())
}

#[cfg(not(any(windows, target_os = "linux")))]
fn service_mode() -> ExitCode {
    eprintln!("sluiced: unsupported operating system");
    ExitCode::from(cli::EXIT_FAILED)
}

/// Run a service management command (`install`, `start`, ...).
#[cfg(windows)]
fn manage(command: cli::Command) -> ExitCode {
    ExitCode::from(service::run(command))
}

#[cfg(target_os = "linux")]
fn manage(command: cli::Command) -> ExitCode {
    ExitCode::from(systemd::run(command))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn manage(_command: cli::Command) -> ExitCode {
    eprintln!("sluiced: unsupported operating system");
    ExitCode::from(cli::EXIT_FAILED)
}

/// Run until `shutdown` resolves. `on_ready` runs once, after the endpoint is
/// bound and capture is up, before the first tick: the service reports
/// "running" from it. The console passes Ctrl+C as `shutdown`, the service
/// passes the stop request, so both leave through the same path (the minute
/// in progress is saved).
async fn serve<S>(shutdown: S, on_ready: impl FnOnce()) -> Result<()>
where
    S: std::future::Future<Output = Result<()>>,
{
    // Bind first: the endpoint admits one daemon, so a second instance stops
    // here instead of restarting the first one's capture session.
    let listener = Listener::bind().map_err(bind_error)?;
    let (mut capture, mut resolver, mut source) = platform()?;
    on_ready();

    let (snapshots, rx) = watch::channel(Snapshot {
        unix_ms: unix_ms(),
        ..Snapshot::default()
    });
    let (connection_frames, connections_rx) = watch::channel(ConnectionsFrame {
        unix_ms: unix_ms(),
        rows: Vec::new(),
        omitted: 0,
        untracked: 0,
    });
    // History is optional: without it the daemon still monitors, and clients
    // asking for history are told it is unavailable.
    let history = match History::open_default() {
        Ok(history) => Some(history),
        Err(e) => {
            tracing::warn!(error = format!("{e:#}"), "running without history");
            None
        }
    };
    let limits = limits_for(history.as_ref());
    if let Some(history) = history.clone() {
        // Changes to DNS, proxy and hosts, a minute apart at most.
        let devices = history.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut last = None;
            loop {
                every.tick().await;
                let history = history.clone();
                last = tokio::task::spawn_blocking(move || {
                    history.watch_settings(&mut last);
                    last
                })
                .await
                .unwrap_or(None);
            }
        });
        // On its own, as it asks the network service, which can hang.
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let history = devices.clone();
                let _ = tokio::task::spawn_blocking(move || history.watch_devices()).await;
            }
        });
    }
    if let Some(limits) = limits.clone() {
        // Rules removed while the service was stopped come back now.
        tokio::task::spawn_blocking(move || limits.start());
    }
    if let Some(limits) = limits.clone() {
        // Schedules start and end without anyone asking.
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(10));
            // No burst after a slow round or a sleep.
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let limits = limits.clone();
                let _ = tokio::task::spawn_blocking(move || limits.tick()).await;
            }
        });
    }
    if let Some(limits) = limits.clone() {
        // On its own, so a network service that hangs stops nothing else.
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(10));
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let limits = limits.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    limits.follow_network(&joined_networks());
                })
                .await;
            }
        });
    }
    let server = tokio::spawn(server::run(
        listener,
        rx,
        connections_rx,
        history.clone(),
        limits.clone(),
    ));

    let mut capture_ok = true;
    let mut table = AppTable::default();
    let mut deltas = Vec::new();
    // Reused every tick: the capture holds a lock while it fills this, so it
    // must never need to grow then.
    let mut flow_deltas: Vec<FlowDelta> = Vec::with_capacity(FLOW_BUFFER);
    let mut flows_ok = true;
    let mut tables = TableCache::new();
    let mut tracker = ConnectionTracker::new();
    let mut resolved: HashMap<Pid, AppInfo> = HashMap::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    // After a stall, carry on a second later instead of firing a burst.
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = Instant::now();
    let mut peaks = PeakTracker::default();
    let mut stats = SelfStats::new();
    // The last history write, so shutdown can wait for it.
    let mut writing: Option<tokio::task::JoinHandle<()>> = None;
    // The live chart is saved now and then too, so a crash or a restart does
    // not empty it. Ticks since the last save, and the save in flight.
    let mut ticks_since_save: u64 = 0;
    let mut saving: Option<tokio::task::JoinHandle<()>> = None;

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
                let ms = unix_ms();
                // The minute in progress is shared with the clients that read
                // it, so it is held from here until the flows are recorded: a
                // reader never sees a tick's bytes without its flows.
                let mut recorder = history.as_ref().map(|h| h.recorder());
                if let (Some(history), Some(rec)) = (&history, recorder.as_mut()) {
                    // A new minute: store the one that just ended.
                    let minute = i64::try_from(ms / 60_000).unwrap_or(0);
                    rec.recent.advance(ms);
                    let closed = rec.usage.advance(minute);
                    let closed_traffic = rec.traffic.advance(minute, closed.as_ref());
                    if closed.is_some() || closed_traffic.is_some() {
                        let history = history.clone();
                        let limits = limits.clone();
                        writing = Some(tokio::spawn(async move {
                            if let Some(closed) = closed {
                                history.write(closed).await;
                            }
                            if let Some(closed) = closed_traffic {
                                history.write_traffic(closed).await;
                                // At once, not at the next tick.
                                if let Some(limits) = limits {
                                    let _ = tokio::task::spawn_blocking(move || {
                                        limits.block_pending();
                                    })
                                    .await;
                                }
                            }
                        }));
                    }
                }
                resolved.clear();
                for d in &deltas {
                    let info = resolved
                        .entry(d.pid)
                        .or_insert_with(|| resolver.resolve(d.pid));
                    table.record(info, d.pid, d.direction, d.bytes, now);
                    if let Some(rec) = recorder.as_mut() {
                        rec.usage.record(info, d.direction, d.bytes);
                        rec.recent.record(ms, d.direction, d.bytes);
                    }
                }
                // A limited app that moved to a new version folder.
                if let Some(limits) = &limits {
                    for info in resolved.values() {
                        if limits.claim_follow(&info.app) {
                            let limits = limits.clone();
                            let (app, name) = (info.app.clone(), info.name.clone());
                            tokio::task::spawn_blocking(move || {
                                // A file that cannot be checked counts as there.
                                limits.follow(&app, &name, |a| {
                                    Path::new(&a.0).try_exists().unwrap_or(true)
                                });
                            });
                        }
                    }
                }
                let elapsed = tick_elapsed(now, last);
                let mut snapshot = table.tick(elapsed, now, ms);
                last = now;
                if let Some(rec) = recorder.as_mut() {
                    rec.rates.push(ms, &snapshot.apps);
                }

                let connections_started = Instant::now();
                flow_deltas.clear();
                let mut untracked = 0;
                if flows_ok {
                    match source.drain_flows(&mut flow_deltas) {
                        Ok(n) => untracked = n,
                        Err(e) => {
                            tracing::warn!(error = %e, "connection flows unavailable");
                            flows_ok = false;
                        }
                    }
                }
                if let Some(rec) = recorder.as_mut() {
                    for f in &flow_deltas {
                        let info = resolved
                            .entry(f.key.pid)
                            .or_insert_with(|| resolver.resolve(f.key.pid));
                        rec.traffic
                            .record_flow(info, &f.key, f.up, f.down, |pid, ip| {
                                source.host_name(pid, ip)
                            });
                    }
                }
                drop(recorder);
                ticks_since_save += 1;
                if ticks_since_save >= SAVE_RECENT_EVERY_TICKS
                    && saving.as_ref().is_none_or(|h| h.is_finished())
                {
                    if let Some(history) = &history {
                        ticks_since_save = 0;
                        let history = history.clone();
                        saving = Some(tokio::spawn(async move { history.save_recent().await }));
                    }
                }
                let rows = tables.refresh(source.as_mut(), now);
                let (counts, frame) = tracker.tick(
                    &flow_deltas,
                    rows,
                    untracked,
                    elapsed,
                    now,
                    ms,
                    |pid, ip| source.host_name(pid, ip),
                    // Apps that moved bytes were resolved above.
                    |pid| resolved.get(&pid).cloned().unwrap_or_else(|| resolver.resolve(pid)),
                );
                source.expire_names(&tracker.live_ips());
                snapshot.connections = counts;
                connection_frames.send_replace(frame);
                tracing::debug!(
                    micros = connections_started.elapsed().as_micros(),
                    "connections tick"
                );
                let (down, up) = snapshot.apps.iter().fold((0u64, 0u64), |(d, u), a| {
                    (d.saturating_add(a.rate.down_bps), u.saturating_add(a.rate.up_bps))
                });
                snapshot.peak_today = peaks.update(peak::today(), down, up, ms);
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
    // Keep the minute in progress: wait for the last write, then store it.
    if let Some(history) = &history {
        if let Some(handle) = writing.take() {
            let _ = handle.await;
        }
        // Wait for a save in flight, then save the live chart once more so
        // the restart that follows picks up right where this stopped.
        if let Some(handle) = saving.take() {
            let _ = handle.await;
        }
        history.save_recent().await;
        let (closed, closed_traffic) = {
            let mut rec = history.recorder();
            let closed = rec.usage.take();
            let closed_traffic = rec.traffic.take(closed.as_ref());
            (closed, closed_traffic)
        };
        if let Some(closed_traffic) = closed_traffic {
            history.write_traffic(closed_traffic).await;
        }
        if let Some(closed) = closed {
            history.write(closed).await;
        }
    }
    // Dropping the capture stops the ETW session.
    drop(capture);
    Ok(())
}

/// Wait for a request to stop: Ctrl+C, and on Windows also Ctrl+Break or
/// the console window closing (Windows waits for this handler, so the
/// capture is still dropped cleanly). Elsewhere also SIGTERM, which systemd
/// sends, and SIGHUP, for the terminal closing.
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
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).context("could not watch for SIGTERM")?;
        let mut hangup = signal(SignalKind::hangup()).context("could not watch for SIGHUP")?;
        tokio::select! {
            r = tokio::signal::ctrl_c() => r.context("could not watch for Ctrl+C")?,
            _ = term.recv() => {}
            _ = hangup.recv() => {}
        }
    }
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
    let taken =
        e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(PIPE_BUSY);
    #[cfg(not(windows))]
    let taken = e.kind() == std::io::ErrorKind::AddrInUse;
    if taken {
        return anyhow::anyhow!(
            "Sluice's connection is already in use by another program \
             (is another sluiced running?)"
        );
    }
    #[cfg(not(windows))]
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        return anyhow::anyhow!("sluiced must run as root, for example with sudo");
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

/// Limits need the history database for their list, and a firewall.
#[cfg(windows)]
fn limits_for(history: Option<&History>) -> Option<Limits> {
    history.map(|history| {
        Limits::new(
            history.clone(),
            Box::new(sluice_limit_win::WindowsLimiter::with_group(
                limits::firewall_group(datadir::is_default()),
            )),
            datadir::is_default(),
        )
    })
}

/// Limits need the history database for their list.
#[cfg(target_os = "linux")]
fn limits_for(history: Option<&History>) -> Option<Limits> {
    history.map(|history| {
        let resolver = sluice_capture_linux::process::ProcAppResolver::default();
        Limits::new(
            history.clone(),
            Box::new(sluice_limit_linux::LinuxLimiter::with_group(
                limits::firewall_group(datadir::is_default()),
                Box::new(resolver),
            )),
            datadir::is_default(),
        )
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn limits_for(_history: Option<&History>) -> Option<Limits> {
    None
}

/// The networks this PC is on, each with its id and name.
#[cfg(windows)]
fn joined_networks() -> Vec<(String, String)> {
    sluice_limit_win::connected_networks()
        .into_iter()
        .map(|n| (n.id, n.name))
        .collect()
}

#[cfg(target_os = "linux")]
fn joined_networks() -> Vec<(String, String)> {
    sluice_limit_linux::networks::connected_networks()
        .into_iter()
        .map(|n| (n.id, n.name))
        .collect()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn joined_networks() -> Vec<(String, String)> {
    Vec::new()
}

type Platform = (
    Box<dyn Capture>,
    Box<dyn AppResolver>,
    Box<dyn ConnectionSource>,
);

#[cfg(windows)]
fn platform() -> Result<Platform> {
    let capture = sluice_capture_win::EtwCapture::new()?;
    let source = capture.connection_source();
    Ok((
        Box::new(capture),
        Box::new(sluice_capture_win::process::WinAppResolver::default()),
        Box::new(source),
    ))
}

#[cfg(target_os = "linux")]
fn platform() -> Result<Platform> {
    let mut capture = sluice_capture_linux::EbpfCapture::new()?;
    let resolver = capture.resolver();
    let source = capture
        .connection_source()
        .context("the capture has no connections")?;
    Ok((Box::new(capture), Box::new(resolver), Box::new(source)))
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

    #[test]
    fn an_endpoint_in_use_says_who_may_hold_it() {
        let taken = std::io::Error::from(if cfg!(windows) {
            std::io::ErrorKind::PermissionDenied
        } else {
            std::io::ErrorKind::AddrInUse
        });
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
