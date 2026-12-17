//! Windows capture backend.
//!
//! Consumes the `Microsoft-Windows-Kernel-Network` ETW provider with
//! `ferrisetw`: TCP/UDP send and receive events carry the PID and size, which
//! are summed per process in an [`Accumulator`]. Needs administrator rights,
//! so it only runs inside `sluiced`.

#![cfg(windows)]

pub mod accumulator;
pub mod events;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::trace::{stop_trace_by_name, UserTrace};
use ferrisetw::{EventRecord, SchemaLocator, GUID};
use sluice_core::{ByteDelta, Capture, Error, Pid, Result};

use crate::accumulator::Accumulator;
use crate::events::{is_loopback, map_event_id};

/// `Microsoft-Windows-Kernel-Network`.
const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
/// The provider's IPv4 (0x10) and IPv6 (0x20) keywords.
const KEYWORDS_IPV4_IPV6: u64 = 0x30;
/// Session name used by `sluiced`.
const SESSION_NAME: &str = "Sluice";
/// Parse errors are logged at most this often.
const PARSE_ERROR_LOG_INTERVAL: Duration = Duration::from_secs(60);

/// ETW-based per-process byte counter. Dropping it stops the ETW session.
pub struct EtwCapture {
    /// Held in an `Option` so `Drop` can take it and call `UserTrace::stop`.
    trace: Option<UserTrace>,
    acc: Arc<Accumulator>,
    parse_errors: Arc<AtomicU64>,
    last_parse_error_log: Option<Instant>,
}

impl EtwCapture {
    /// Starts the `Sluice` ETW session.
    pub fn new() -> Result<Self> {
        Self::with_session_name(SESSION_NAME)
    }

    /// Starts an ETW session with the given name. A stale session with the
    /// same name (left behind by a crash or kill) is stopped first.
    pub fn with_session_name(name: &str) -> Result<Self> {
        let acc = Arc::new(Accumulator::default());
        let parse_errors = Arc::new(AtomicU64::new(0));

        let provider = {
            let acc = Arc::clone(&acc);
            let parse_errors = Arc::clone(&parse_errors);
            Provider::by_guid(KERNEL_NETWORK)
                .any(KEYWORDS_IPV4_IPV6)
                .add_callback(move |record: &EventRecord, locator: &SchemaLocator| {
                    on_event(record, locator, &acc, &parse_errors);
                })
                .build()
        };

        // Clears a stale session of the same name; "not found" is the normal case.
        let _ = stop_trace_by_name(name);

        let trace = UserTrace::new()
            .named(name.to_owned())
            .enable(provider)
            .start_and_process()
            .map_err(|e| {
                Error::Backend(format!(
                    "could not start the ETW session ({e:?}); sluiced must run as administrator"
                ))
            })?;

        Ok(Self {
            trace: Some(trace),
            acc,
            parse_errors,
            last_parse_error_log: None,
        })
    }

    /// Logs the parse errors counted by the callback, at most once per minute.
    fn log_parse_errors(&mut self) {
        let due = self
            .last_parse_error_log
            .is_none_or(|at| at.elapsed() >= PARSE_ERROR_LOG_INTERVAL);
        if !due || self.parse_errors.load(Ordering::Relaxed) == 0 {
            return;
        }
        let count = self.parse_errors.swap(0, Ordering::Relaxed);
        tracing::warn!(count, "could not parse some Kernel-Network ETW events");
        self.last_parse_error_log = Some(Instant::now());
    }
}

impl Capture for EtwCapture {
    fn drain(&mut self, out: &mut Vec<ByteDelta>) -> Result<()> {
        self.acc.drain_into(out);
        self.log_parse_errors();
        Ok(())
    }
}

impl Drop for EtwCapture {
    fn drop(&mut self) {
        if let Some(trace) = self.trace.take() {
            if let Err(e) = trace.stop() {
                tracing::warn!("could not stop the ETW session: {e:?}");
            }
        }
    }
}

/// ETW callback. Runs on ferrisetw's processing thread and must never panic.
fn on_event(
    record: &EventRecord,
    locator: &SchemaLocator,
    acc: &Accumulator,
    parse_errors: &AtomicU64,
) {
    let Some((direction, protocol)) = map_event_id(record.event_id()) else {
        return;
    };
    match parse_transfer(record, locator) {
        Some(t) if is_loopback(&t.saddr) || is_loopback(&t.daddr) => {}
        Some(t) => acc.add(t.pid, direction, protocol, u64::from(t.size)),
        None => {
            parse_errors.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The fields of a Kernel-Network send/receive event that Sluice uses.
struct Transfer {
    pid: Pid,
    size: u32,
    saddr: std::net::IpAddr,
    daddr: std::net::IpAddr,
}

fn parse_transfer(record: &EventRecord, locator: &SchemaLocator) -> Option<Transfer> {
    let schema = locator.event_schema(record).ok()?;
    let parser = Parser::create(record, &schema);
    Some(Transfer {
        pid: parser.try_parse("PID").ok()?,
        size: parser.try_parse("size").ok()?,
        saddr: parser.try_parse("saddr").ok()?,
        daddr: parser.try_parse("daddr").ok()?,
    })
}
