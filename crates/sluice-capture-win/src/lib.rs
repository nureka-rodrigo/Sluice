//! Windows capture backend.
//!
//! Consumes the `Microsoft-Windows-Kernel-Network` ETW provider with
//! `ferrisetw`: TCP/UDP send and receive events carry the PID and size, which
//! are summed per process in an [`Accumulator`] and per flow in a
//! [`FlowTable`]. The `Microsoft-Windows-DNS-Client` provider on the same
//! session feeds a [`NameCache`] of host names. Needs administrator rights,
//! so it only runs inside `sluiced`.

#![cfg(windows)]

pub mod accumulator;
pub mod dns;
pub mod events;
pub mod flows;
pub mod process;
pub mod tables;

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::trace::{stop_trace_by_name, UserTrace};
use ferrisetw::{EventRecord, SchemaLocator, GUID};
use sluice_core::{
    canonical, ByteDelta, Capture, ConnectionSource, Error, FlowDelta, FlowKey, Pid, Result,
    TableRow,
};
use windows_sys::Win32::System::Diagnostics::Etw::EVENT_RECORD;

use crate::accumulator::Accumulator;
use crate::dns::NameCache;
use crate::events::{
    is_ipv6_event, is_loopback, map_event_id, read_transfer, remote_end, Transfer,
};
use crate::flows::FlowTable;
use crate::tables::TableReader;

/// `Microsoft-Windows-Kernel-Network`.
const KERNEL_NETWORK: GUID = GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88);
/// The provider's IPv4 (0x10) and IPv6 (0x20) keywords.
const KEYWORDS_IPV4_IPV6: u64 = 0x30;
/// `Microsoft-Windows-DNS-Client`.
const DNS_CLIENT: GUID = GUID::from_u128(0x1c95126e_7eea_49a9_a3fe_a378b03ddb4d);
/// DNS-Client event: a query completed.
const DNS_QUERY_COMPLETED: u16 = 3008;
/// Session name used by `sluiced`.
const SESSION_NAME: &str = "Sluice";
/// Parse errors are logged at most this often.
const PARSE_ERROR_LOG_INTERVAL: Duration = Duration::from_secs(60);

/// ETW-based per-process byte counter. Dropping it stops the ETW session.
pub struct EtwCapture {
    /// Held in an `Option` so `Drop` can take it and call `UserTrace::stop`.
    trace: Option<UserTrace>,
    shared: Arc<Shared>,
    last_parse_error_log: Option<Instant>,
}

/// State shared between the ETW callback thread and [`EtwCapture`].
#[derive(Default)]
struct Shared {
    acc: Accumulator,
    flows: FlowTable,
    parse_errors: AtomicU64,
    layouts: LayoutCache,
    names: Mutex<NameCache>,
    /// Set once a DNS event could not be read, so that is logged once.
    dns_parse_warned: AtomicBool,
}

impl EtwCapture {
    /// Starts the `Sluice` ETW session.
    pub fn new() -> Result<Self> {
        Self::with_session_name(SESSION_NAME)
    }

    /// Starts an ETW session with the given name. A stale session with the
    /// same name (left behind by a crash or kill) is stopped first.
    pub fn with_session_name(name: &str) -> Result<Self> {
        let shared = Arc::new(Shared::default());

        let kernel_network = || {
            let shared = Arc::clone(&shared);
            Provider::by_guid(KERNEL_NETWORK)
                .any(KEYWORDS_IPV4_IPV6)
                .add_callback(move |record: &EventRecord, locator: &SchemaLocator| {
                    shared.on_event(record, locator);
                })
                .build()
        };
        let dns_client = || {
            let shared = Arc::clone(&shared);
            Provider::by_guid(DNS_CLIENT)
                .add_callback(move |record: &EventRecord, locator: &SchemaLocator| {
                    shared.on_dns_event(record, locator);
                })
                .build()
        };

        // Clears a stale session of the same name; "not found" is the normal case.
        let _ = stop_trace_by_name(name);

        let start = |dns: bool| {
            let builder = UserTrace::new()
                .named(name.to_owned())
                .enable(kernel_network());
            let builder = if dns {
                builder.enable(dns_client())
            } else {
                builder
            };
            builder.start_and_process()
        };
        // ferrisetw enables every provider inside `start`, so a failure of the
        // DNS one fails the whole call and leaves a half-started session. Retry
        // without DNS: the byte counts matter more than the host names.
        let trace = match start(true) {
            Ok(trace) => trace,
            Err(dns_error) => {
                let _ = stop_trace_by_name(name);
                let trace = start(false).map_err(|e| {
                    Error::Backend(format!(
                        "could not start the ETW session ({e:?}); sluiced must run as administrator"
                    ))
                })?;
                tracing::warn!(
                    "could not enable the DNS-Client ETW provider ({dns_error:?}); \
                     connections will have no host names"
                );
                trace
            }
        };

        Ok(Self {
            trace: Some(trace),
            shared,
            last_parse_error_log: None,
        })
    }

    /// A handle for per-flow detail. It shares this capture's state; once the
    /// capture is dropped the ETW session stops and the handle sees no new
    /// data.
    pub fn connection_source(&self) -> EtwConnections {
        EtwConnections {
            shared: Arc::clone(&self.shared),
            tables: TableReader::default(),
        }
    }

    /// Logs the parse errors counted by the callback, at most once per minute.
    fn log_parse_errors(&mut self) {
        let errors = &self.shared.parse_errors;
        let due = self
            .last_parse_error_log
            .is_none_or(|at| at.elapsed() >= PARSE_ERROR_LOG_INTERVAL);
        if !due || errors.load(Ordering::Relaxed) == 0 {
            return;
        }
        let count = errors.swap(0, Ordering::Relaxed);
        tracing::warn!(count, "could not parse some Kernel-Network ETW events");
        self.last_parse_error_log = Some(Instant::now());
    }
}

impl Capture for EtwCapture {
    fn drain(&mut self, out: &mut Vec<ByteDelta>) -> Result<()> {
        self.shared.acc.drain_into(out);
        self.log_parse_errors();
        Ok(())
    }
}

/// Per-flow byte counts from the capture's ETW session, as a
/// [`ConnectionSource`]. Created by [`EtwCapture::connection_source`].
pub struct EtwConnections {
    shared: Arc<Shared>,
    tables: TableReader,
}

impl ConnectionSource for EtwConnections {
    fn drain_flows(&mut self, out: &mut Vec<FlowDelta>) -> Result<u32> {
        Ok(self.shared.flows.drain_into(out))
    }

    fn table(&mut self, out: &mut Vec<TableRow>) -> Result<()> {
        self.tables.read(out)
    }

    fn host_name(&self, pid: Pid, ip: IpAddr) -> Option<String> {
        let names = self.shared.names.lock().unwrap_or_else(|e| e.into_inner());
        names.get(pid, ip).map(str::to_owned)
    }

    fn expire_names(&mut self, live: &HashSet<IpAddr>) {
        let mut names = self.shared.names.lock().unwrap_or_else(|e| e.into_inner());
        names.expire(Instant::now(), live);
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

impl Shared {
    /// ETW callback. Runs on ferrisetw's processing thread, must never panic,
    /// and does not allocate in steady state (once each event id's layout is
    /// checked).
    fn on_event(&self, record: &EventRecord, locator: &SchemaLocator) {
        let Some((direction, protocol)) = map_event_id(record.event_id()) else {
            return;
        };
        match self.transfer(record, locator) {
            Some(t) if is_loopback(&t.saddr) || is_loopback(&t.daddr) => {}
            Some(t) => {
                let bytes = u64::from(t.size);
                self.acc.add(t.pid, direction, protocol, bytes);
                let (remote_ip, remote_port, local_port) = remote_end(direction, &t);
                let key = FlowKey {
                    pid: t.pid,
                    protocol,
                    local_port,
                    remote_ip: canonical(remote_ip),
                    remote_port,
                };
                self.flows.add(key, direction, bytes);
            }
            None => {
                self.parse_errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// DNS-Client callback. Runs on ferrisetw's processing thread; a panic
    /// here would exit the process, so the parser calls are guarded (see
    /// [`read_dns_query`]). Allocates, which is fine: query completions are rare and
    /// this is not the Kernel-Network path. An event that does not have the
    /// expected fields adds no name.
    fn on_dns_event(&self, record: &EventRecord, locator: &SchemaLocator) {
        if record.event_id() != DNS_QUERY_COMPLETED {
            return;
        }
        let Some((name, status, results)) = read_dns_query(record, locator) else {
            if !self.dns_parse_warned.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    "DNS-Client query event has an unexpected layout; host names may be missing"
                );
            }
            return;
        };
        if status != 0 {
            return;
        }
        let mut names = self.names.lock().unwrap_or_else(|e| e.into_inner());
        names.record_answer(record.process_id(), &name, &results, Instant::now());
    }

    /// Reads the event's fields at fixed offsets once its (id, version)
    /// layout has been checked against ferrisetw's schema parser. Until then,
    /// and for any layout that does not match, it uses the parser.
    fn transfer(&self, record: &EventRecord, locator: &SchemaLocator) -> Option<Transfer> {
        let (id, version) = (record.event_id(), record.version());
        let ipv6 = is_ipv6_event(id);
        match self.layouts.get(id, version) {
            Some(Layout::Fixed) => read_transfer(ipv6, user_data(record)),
            Some(Layout::Parser) => parse_with_schema(record, locator),
            None => {
                // An unparseable event leaves the layout unchecked: the next
                // event of this id tries again.
                let parsed = parse_with_schema(record, locator)?;
                if read_transfer(ipv6, user_data(record)) == Some(parsed) {
                    self.layouts.set(id, version, Layout::Fixed);
                } else {
                    self.layouts.set(id, version, Layout::Parser);
                    tracing::warn!(
                        id,
                        version,
                        "Kernel-Network event layout is not the expected one; \
                         using the slower schema parser for it"
                    );
                }
                Some(parsed)
            }
        }
    }
}

/// Reads the fields through the event's schema. Allocates (ferrisetw's parser
/// caches property names), so it only runs to check a layout, or for an
/// event whose layout did not match.
fn parse_with_schema(record: &EventRecord, locator: &SchemaLocator) -> Option<Transfer> {
    let schema = locator.event_schema(record).ok()?;
    let parser = Parser::create(record, &schema);
    Some(Transfer {
        pid: parser.try_parse("PID").ok()?,
        size: parser.try_parse("size").ok()?,
        saddr: parser.try_parse("saddr").ok()?,
        daddr: parser.try_parse("daddr").ok()?,
        // ferrisetw reads integers in native order, but ports are in network
        // order in the payload.
        dport: u16::from_be(parser.try_parse::<u16>("dport").ok()?),
        sport: u16::from_be(parser.try_parse::<u16>("sport").ok()?),
    })
}

/// `QueryName`, `QueryStatus` and `QueryResults` of a DNS-Client query-completed event.
///
/// ferrisetw turns a panic in a provider callback into `process::exit(1)`,
/// which would kill `sluiced`, so the schema parser runs under
/// `catch_unwind`: a panic reads like an event with no names (warned once).
fn read_dns_query(record: &EventRecord, locator: &SchemaLocator) -> Option<(String, u32, String)> {
    static PANIC_WARNED: AtomicBool = AtomicBool::new(false);
    let parsed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let schema = locator.event_schema(record).ok()?;
        let parser = Parser::create(record, &schema);
        Some((
            parser.try_parse("QueryName").ok()?,
            parser.try_parse("QueryStatus").ok()?,
            // A query with no answers can have an empty or missing result string.
            parser.try_parse("QueryResults").unwrap_or_default(),
        ))
    }));
    match parsed {
        Ok(fields) => fields,
        Err(_) => {
            if !PANIC_WARNED.swap(true, Ordering::Relaxed) {
                tracing::warn!("DNS-Client event parser panicked; host names may be missing");
            }
            None
        }
    }
}

/// How the fields of one (event id, version) are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Fixed offsets ([`read_transfer`]), allocation-free.
    Fixed,
    /// ferrisetw's schema parser.
    Parser,
}

/// Checked layouts, one slot per byte-carrying event id. A slot holds 0 while
/// unchecked, otherwise `layout << 8 | version`. A version change re-checks.
#[derive(Default)]
struct LayoutCache {
    slots: [AtomicU16; 8],
}

impl LayoutCache {
    const FIXED: u16 = 1;
    const PARSER: u16 = 2;

    fn slot(&self, id: u16) -> Option<&AtomicU16> {
        let index = match id {
            10 => 0,
            11 => 1,
            26 => 2,
            27 => 3,
            42 => 4,
            43 => 5,
            58 => 6,
            59 => 7,
            _ => return None,
        };
        self.slots.get(index)
    }

    fn get(&self, id: u16, version: u8) -> Option<Layout> {
        let value = self.slot(id)?.load(Ordering::Relaxed);
        if value & 0xff != u16::from(version) {
            return None;
        }
        match value >> 8 {
            Self::FIXED => Some(Layout::Fixed),
            Self::PARSER => Some(Layout::Parser),
            _ => None,
        }
    }

    fn set(&self, id: u16, version: u8, layout: Layout) {
        let tag = match layout {
            Layout::Fixed => Self::FIXED,
            Layout::Parser => Self::PARSER,
        };
        if let Some(slot) = self.slot(id) {
            slot.store(tag << 8 | u16::from(version), Ordering::Relaxed);
        }
    }
}

// `user_data` relies on these: ferrisetw's `EventRecord` and windows-sys's
// `EVENT_RECORD` must be the same size and alignment.
const _: () = assert!(size_of::<EventRecord>() == size_of::<EVENT_RECORD>());
const _: () = assert!(align_of::<EventRecord>() == align_of::<EVENT_RECORD>());

/// The event's payload (`UserData`). Thin FFI wrapper: ferrisetw keeps its
/// own accessor (`EventRecord::user_buffer`) crate-private.
fn user_data(record: &EventRecord) -> &[u8] {
    // SAFETY: ferrisetw declares `EventRecord` `#[repr(transparent)]` over the
    // Win32 `EVENT_RECORD`, and windows-sys's `EVENT_RECORD` is the same
    // `#[repr(C)]` struct (size and alignment asserted above), so the cast
    // reads valid fields of the record ETW handed to the callback.
    let raw = unsafe { &*(record as *const EventRecord).cast::<EVENT_RECORD>() };
    if raw.UserData.is_null() || raw.UserDataLength == 0 {
        return &[];
    }
    // SAFETY: ETW guarantees `UserData` points to `UserDataLength` readable
    // bytes for the duration of the callback, which outlives the borrow of
    // `record`. ferrisetw's own `user_buffer` builds the same slice.
    unsafe {
        std::slice::from_raw_parts(raw.UserData.cast::<u8>(), usize::from(raw.UserDataLength))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_cache_is_per_id_and_version() {
        let cache = LayoutCache::default();
        assert_eq!(cache.get(10, 0), None);
        cache.set(10, 0, Layout::Fixed);
        cache.set(59, 2, Layout::Parser);
        assert_eq!(cache.get(10, 0), Some(Layout::Fixed));
        assert_eq!(cache.get(59, 2), Some(Layout::Parser));
        assert_eq!(cache.get(11, 0), None);
        // A different version of a checked id is unchecked again.
        assert_eq!(cache.get(10, 1), None);
        // Ids without a byte count have no slot.
        cache.set(12, 0, Layout::Fixed);
        assert_eq!(cache.get(12, 0), None);
    }
}
