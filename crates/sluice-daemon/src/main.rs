//! `sluiced`: the privileged background service. Owns capture, the rate
//! engine, the limiter and the history store; serves clients over IPC.
//!
//! Current state: runs the 1 Hz rate loop over the platform capture backend.
//! Service registration and the IPC server come next.

#[allow(dead_code)] // wired into the 1 Hz loop in Task 6
mod apps;
#[allow(dead_code)] // wired in Task 6
mod server;

use std::cmp::Reverse;
use std::time::{Duration, Instant};

use anyhow::Result;
use sluice_core::{Capture, Pid, RateEngine};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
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

    let mut capture = platform_capture()?;
    let mut capture_ok = true;
    let mut engine: RateEngine<Pid> = RateEngine::new();
    let mut deltas = Vec::new();
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    let mut last = Instant::now();

    let shutdown = tokio::signal::ctrl_c();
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
                for d in &deltas {
                    engine.record(d.pid, d.direction, d.bytes);
                }
                let now = Instant::now();
                let mut rates = engine.tick(now.duration_since(last));
                last = now;
                rates.sort_by_key(|(_, r)| Reverse(r.up_bps.saturating_add(r.down_bps)));
                for (pid, r) in rates.iter().take(5) {
                    tracing::debug!(pid, up = r.up_bps, down = r.down_bps, "rate");
                }
            }
            _ = &mut shutdown => {
                tracing::info!("shutting down");
                break;
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn platform_capture() -> Result<Box<dyn Capture>> {
    Ok(Box::new(sluice_capture_win::EtwCapture::new()?))
}

#[cfg(target_os = "linux")]
fn platform_capture() -> Result<Box<dyn Capture>> {
    Ok(Box::new(sluice_capture_linux::EbpfCapture::new()?))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn platform_capture() -> Result<Box<dyn Capture>> {
    anyhow::bail!("unsupported operating system")
}
