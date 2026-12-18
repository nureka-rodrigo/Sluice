//! The connection tracker: merges ETW flow bytes, the OS connection tables
//! and DNS host names into the rows of the Connections screen.
//!
//! The tracker is pure: time, names and PID resolution are passed in, so
//! every rule is testable with a fake clock.
//!
//! Rules (spec "Builder check answers", 3):
//! - A TCP row in the OS table is open. A TCP flow with traffic but no table
//!   row closes [`TCP_GRACE`] after its last packet.
//! - A UDP flow is open while it had traffic in the last [`UDP_IDLE`].
//! - A closed row stays [`CLOSED_KEEP`], then goes. Closed rows are not
//!   counted.
//! - Listeners (TCP `LISTEN`, bound UDP) are listed, not counted.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sluice_core::{
    canonical, is_local_network, AppInfo, ConnectionSource, FlowDelta, FlowKey, Pid, Protocol,
    Rate, TableRow, TableState,
};
use sluice_ipc::{
    ConnState, Connection, ConnectionCounts, ConnectionsFrame, Scope, Transport,
    MAX_CONNECTION_ROWS, MAX_FRAME,
};

use crate::apps::{truncate_chars, MAX_NAME_CHARS, MAX_PATH_CHARS};

/// A UDP flow with no traffic for this long is closed.
pub const UDP_IDLE: Duration = Duration::from_secs(30);
/// A TCP flow with traffic but no table row closes this long after its last
/// packet.
pub const TCP_GRACE: Duration = Duration::from_secs(5);
/// How long a closed row stays listed.
pub const CLOSED_KEEP: Duration = Duration::from_secs(10);

/// Size of the reused flow buffer: the capture's flow table capacity, so a
/// full drain never reallocates while the table's lock is held.
pub const FLOW_BUFFER: usize = 8_192;

/// Most rows the tracker holds, open or closed. A flood of flows (port scan,
/// torrent) would otherwise keep up to [`UDP_IDLE`] seconds of 8,192 new
/// flows each. Rows the tracker has no room for add to `untracked` (one per
/// row), as the capture's own flow-table overflow (counted in packets) does:
/// a full-table signal, not a count of flows.
pub const MAX_TRACKED_ROWS: usize = 16_384;

/// Longest host name listed, in characters (a DNS name is at most 253).
const MAX_HOST_CHARS: usize = 255;

/// The part of an encoded row that is not text: tags, numbers, the address.
/// Measured with the widest values, rounded up.
const ROW_FIXED_BYTES: usize = 512;

/// Room kept in a frame for the envelope (tag, `unix_ms`, `omitted`,
/// `untracked`).
const FRAME_ENVELOPE_BYTES: usize = 1024;

/// How often a failed table read is logged.
const TABLE_WARNING_EVERY: Duration = Duration::from_secs(60);

/// A listener has no remote end; it is keyed with this address and port 0.
const NO_REMOTE: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);

struct Row {
    info: Arc<AppInfo>,
    first_seen: Instant,
    first_seen_ms: u64,
    before_start: bool,
    last_traffic: Option<Instant>,
    /// Present in this tick's OS table.
    in_table: bool,
    /// Bytes this tick.
    down: u64,
    up: u64,
    rate: Rate,
    /// Last state the OS table reported (TCP only).
    table_state: Option<ConnState>,
    state: ConnState,
    host: Option<String>,
    closed_at: Option<Instant>,
}

impl Row {
    fn new(info: Arc<AppInfo>, now: Instant, unix_ms: u64, before_start: bool) -> Self {
        Self {
            info,
            first_seen: now,
            first_seen_ms: unix_ms,
            before_start,
            last_traffic: None,
            in_table: false,
            down: 0,
            up: 0,
            rate: Rate::default(),
            table_state: None,
            state: ConnState::Open,
            host: None,
            closed_at: None,
        }
    }

    fn busy(&self) -> u64 {
        self.rate.down_bps.saturating_add(self.rate.up_bps)
    }

    fn is_closed(&self) -> bool {
        self.closed_at.is_some()
    }

    fn is_listening(&self) -> bool {
        self.state == ConnState::Listening
    }

    /// Open and not a listener: what the counts include.
    fn is_counted(&self) -> bool {
        !self.is_closed() && !self.is_listening()
    }
}

pub struct ConnectionTracker {
    rows: HashMap<FlowKey, Row>,
    /// PID to app, filled once per tick.
    resolved: HashMap<Pid, Arc<AppInfo>>,
    first_tick: bool,
}

impl ConnectionTracker {
    /// Rows seen on the first tick were already open when the daemon
    /// started.
    pub fn new() -> Self {
        Self {
            rows: HashMap::new(),
            resolved: HashMap::new(),
            first_tick: true,
        }
    }

    /// IPs (canonical) that have a live connection: their names are kept.
    pub fn live_ips(&self) -> HashSet<IpAddr> {
        self.rows
            .iter()
            .filter(|(key, row)| !row.is_closed() && key.remote_port != 0)
            .map(|(key, _)| canonical(key.remote_ip))
            .collect()
    }

    /// One tick. `names(pid, ip)` and `resolve(pid)` are injected so the
    /// tracker stays pure; `names` takes a lock shared with the capture, so
    /// it is called at most once per open row per tick (and not at all once
    /// a row has a name).
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        flows: &[FlowDelta],
        table: &[TableRow],
        untracked: u32,
        elapsed: Duration,
        now: Instant,
        unix_ms: u64,
        names: impl Fn(Pid, IpAddr) -> Option<String>,
        mut resolve: impl FnMut(Pid) -> AppInfo,
    ) -> (ConnectionCounts, ConnectionsFrame) {
        let before_start = self.first_tick;
        self.first_tick = false;
        self.resolved.clear();

        for row in self.rows.values_mut() {
            row.down = 0;
            row.up = 0;
            row.in_table = false;
        }

        let mut dropped = 0u32;
        let mut new_row = |rows: &mut HashMap<FlowKey, Row>,
                           resolved: &mut HashMap<Pid, Arc<AppInfo>>,
                           key: FlowKey|
         -> bool {
            if rows.contains_key(&key) {
                return true;
            }
            if rows.len() >= MAX_TRACKED_ROWS {
                dropped = dropped.saturating_add(1);
                return false;
            }
            let info = Arc::clone(
                resolved
                    .entry(key.pid)
                    .or_insert_with(|| Arc::new(resolve(key.pid))),
            );
            rows.insert(key, Row::new(info, now, unix_ms, before_start));
            true
        };

        for f in flows {
            if !new_row(&mut self.rows, &mut self.resolved, f.key) {
                continue;
            }
            if let Some(row) = self.rows.get_mut(&f.key) {
                row.down = row.down.saturating_add(f.down);
                row.up = row.up.saturating_add(f.up);
                row.last_traffic = Some(now);
            }
        }

        for t in table {
            let Some(state) = table_state(t) else {
                continue;
            };
            let key = FlowKey {
                pid: t.pid,
                protocol: t.protocol,
                local_port: t.local_port,
                remote_ip: t.remote.map_or(NO_REMOTE, |(ip, _)| canonical(ip)),
                remote_port: t.remote.map_or(0, |(_, port)| port),
            };
            if !new_row(&mut self.rows, &mut self.resolved, key) {
                continue;
            }
            if let Some(row) = self.rows.get_mut(&key) {
                row.in_table = true;
                if t.protocol == Protocol::Tcp {
                    row.table_state = Some(state);
                }
            }
        }

        let secs = elapsed.as_secs_f64();
        let per_sec = |bytes: u64| {
            if secs > 0.0 {
                (bytes as f64 / secs).round() as u64
            } else {
                0
            }
        };

        for (key, row) in &mut self.rows {
            let listener = key.remote_port == 0 && key.remote_ip == NO_REMOTE;
            let limit = if key.protocol == Protocol::Tcp {
                TCP_GRACE
            } else {
                UDP_IDLE
            };
            let recent = row
                .last_traffic
                .is_some_and(|t| now.saturating_duration_since(t) < limit);
            if row.in_table || recent {
                if row.closed_at.take().is_some() {
                    // The same socket pair again: a new connection.
                    row.first_seen = now;
                    row.first_seen_ms = unix_ms;
                    row.before_start = false;
                    row.host = None;
                }
                row.state = if listener {
                    ConnState::Listening
                } else if key.protocol == Protocol::Udp {
                    ConnState::Open
                } else {
                    row.table_state.unwrap_or(ConnState::Established)
                };
                row.rate = Rate {
                    down_bps: per_sec(row.down),
                    up_bps: per_sec(row.up),
                };
            } else if row.closed_at.is_none() {
                // The row is kept CLOSED_KEEP from when it is first shown
                // closed, not from when it nominally closed: an idle
                // connection can have closed long before the table showed it.
                row.closed_at = Some(now);
                row.state = ConnState::Closed;
                row.rate = Rate::default();
            }
        }
        self.rows.retain(|_, row| {
            row.closed_at
                .is_none_or(|at| now.saturating_duration_since(at) < CLOSED_KEEP)
        });

        // Open rows: the owning app (re-resolved each tick, so a reused PID
        // shows its new app) and the host name.
        for (key, row) in &mut self.rows {
            if row.is_closed() {
                continue;
            }
            let info = self
                .resolved
                .entry(key.pid)
                .or_insert_with(|| Arc::new(resolve(key.pid)));
            if **info != *row.info {
                row.info = Arc::clone(info);
            }
            if row.host.is_none() && key.remote_port != 0 {
                row.host = names(key.pid, key.remote_ip);
            }
        }

        let mut counted = 0u32;
        let mut apps = HashSet::new();
        for row in self.rows.values().filter(|row| row.is_counted()) {
            counted += 1;
            apps.insert(&row.info.app);
        }
        let counts = ConnectionCounts {
            total: counted,
            apps: u32::try_from(apps.len()).unwrap_or(u32::MAX),
        };

        let frame = self.frame(unix_ms, untracked.saturating_add(dropped));
        (counts, frame)
    }

    fn frame(&self, unix_ms: u64, untracked: u32) -> ConnectionsFrame {
        let mut rows: Vec<(&FlowKey, &Row)> = self.rows.iter().collect();
        let mut omitted = 0usize;
        if rows.len() > MAX_CONNECTION_ROWS {
            // Cut closed rows first, then listeners, then the idlest open.
            let keep_order = |a: &(&FlowKey, &Row), b: &(&FlowKey, &Row)| {
                tier(a.1).cmp(&tier(b.1)).then_with(|| order(a, b))
            };
            rows.select_nth_unstable_by(MAX_CONNECTION_ROWS, keep_order);
            omitted = rows.len() - MAX_CONNECTION_ROWS;
            rows.truncate(MAX_CONNECTION_ROWS);
        }
        rows.sort_unstable_by(order);

        // JSON can double a backslash, so size by twice the text. The frame
        // limit is a backstop: normal rows come to about 500 bytes.
        let mut budget = MAX_FRAME - FRAME_ENVELOPE_BYTES;
        let mut keep = rows.len();
        for (i, (_, row)) in rows.iter().enumerate() {
            let text = row.info.app.0.len().min(2 * MAX_PATH_CHARS)
                + row.info.name.len().min(2 * MAX_NAME_CHARS)
                + row.host.as_ref().map_or(0, |h| h.len().min(MAX_HOST_CHARS));
            let size = ROW_FIXED_BYTES + 2 * text;
            if size > budget {
                keep = i;
                break;
            }
            budget -= size;
        }
        omitted += rows.len() - keep;
        rows.truncate(keep);

        ConnectionsFrame {
            unix_ms,
            rows: rows
                .into_iter()
                .map(|(key, row)| connection(key, row))
                .collect(),
            omitted: u32::try_from(omitted).unwrap_or(u32::MAX),
            untracked,
        }
    }
}

/// Busiest first (down plus up), then the older row first. The last keys
/// only make ties stable.
fn order(a: &(&FlowKey, &Row), b: &(&FlowKey, &Row)) -> std::cmp::Ordering {
    b.1.busy()
        .cmp(&a.1.busy())
        .then_with(|| a.1.first_seen.cmp(&b.1.first_seen))
        .then_with(|| a.0.local_port.cmp(&b.0.local_port))
        .then_with(|| a.0.remote_port.cmp(&b.0.remote_port))
        .then_with(|| a.0.pid.cmp(&b.0.pid))
}

/// Cut order when the frame is full: open rows are kept longest.
fn tier(row: &Row) -> u8 {
    if row.is_closed() {
        2
    } else if row.is_listening() {
        1
    } else {
        0
    }
}

fn connection(key: &FlowKey, row: &Row) -> Connection {
    let listener = row.is_listening() || (key.remote_port == 0 && key.remote_ip == NO_REMOTE);
    let mut app = row.info.app.clone();
    truncate_chars(&mut app.0, MAX_PATH_CHARS);
    let mut name = row.info.name.clone();
    truncate_chars(&mut name, MAX_NAME_CHARS);
    let mut host = row.host.clone();
    if let Some(h) = &mut host {
        truncate_chars(h, MAX_HOST_CHARS);
    }
    Connection {
        app,
        name,
        pid: key.pid,
        transport: match key.protocol {
            Protocol::Tcp => Transport::Tcp,
            Protocol::Udp => Transport::Udp,
        },
        state: row.state,
        local_port: key.local_port,
        remote_ip: (!listener).then_some(key.remote_ip),
        remote_port: (!listener).then_some(key.remote_port),
        host: if listener { None } else { host },
        scope: (!listener).then(|| {
            if is_local_network(key.remote_ip) {
                Scope::Local
            } else {
                Scope::Internet
            }
        }),
        rate: row.rate,
        first_seen_ms: row.first_seen_ms,
        before_start: row.before_start,
    }
}

/// The state of a table row as listed. `None` for rows that are not listed:
/// `TIME_WAIT` (owned by the OS, and numerous), and the end states that only
/// show while a socket is being torn down.
fn table_state(row: &TableRow) -> Option<ConnState> {
    let Some(state) = row.state else {
        // UDP: bound with no remote end.
        return Some(ConnState::Listening);
    };
    Some(match state {
        TableState::Listen => ConnState::Listening,
        TableState::SynSent => ConnState::SynSent,
        TableState::SynReceived => ConnState::SynReceived,
        TableState::Established => ConnState::Established,
        TableState::FinWait1 => ConnState::FinWait1,
        TableState::FinWait2 => ConnState::FinWait2,
        TableState::CloseWait => ConnState::CloseWait,
        TableState::Closing => ConnState::Closing,
        TableState::LastAck => ConnState::LastAck,
        TableState::TimeWait | TableState::DeleteTcb | TableState::Closed => return None,
    })
}

/// Reads the OS tables each tick and keeps the last good read, so a failed
/// read is not taken for "no sockets" (which would close every row).
pub struct TableCache {
    rows: Vec<TableRow>,
    scratch: Vec<TableRow>,
    last_warning: Option<Instant>,
}

impl TableCache {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            scratch: Vec::new(),
            last_warning: None,
        }
    }

    /// Read the table. On failure, the previous rows stay (the read may have
    /// left partial rows in the scratch buffer, which are discarded) and a
    /// warning is logged at most once a minute.
    pub fn refresh(&mut self, source: &mut dyn ConnectionSource, now: Instant) -> &[TableRow] {
        self.scratch.clear();
        match source.table(&mut self.scratch) {
            Ok(()) => std::mem::swap(&mut self.rows, &mut self.scratch),
            Err(e) => {
                if self
                    .last_warning
                    .is_none_or(|at| now.saturating_duration_since(at) >= TABLE_WARNING_EVERY)
                {
                    self.last_warning = Some(now);
                    tracing::warn!(error = %e, "could not read the connection tables; keeping the last ones");
                }
            }
        }
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::AppId;
    use std::cell::{Cell, RefCell};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn key(
        pid: Pid,
        protocol: Protocol,
        local_port: u16,
        remote: &str,
        remote_port: u16,
    ) -> FlowKey {
        FlowKey {
            pid,
            protocol,
            local_port,
            remote_ip: ip(remote),
            remote_port,
        }
    }

    fn flow(key: FlowKey, down: u64, up: u64) -> FlowDelta {
        FlowDelta { key, down, up }
    }

    fn tcp_row(pid: Pid, local_port: u16, remote: &str, remote_port: u16) -> TableRow {
        TableRow {
            pid,
            protocol: Protocol::Tcp,
            local_port,
            remote: Some((ip(remote), remote_port)),
            state: Some(TableState::Established),
        }
    }

    fn listener(pid: Pid, protocol: Protocol, local_port: u16) -> TableRow {
        TableRow {
            pid,
            protocol,
            local_port,
            remote: None,
            state: (protocol == Protocol::Tcp).then_some(TableState::Listen),
        }
    }

    fn app(pid: Pid) -> AppInfo {
        AppInfo {
            app: AppId(format!(r"c:\apps\app{pid}.exe")),
            name: format!("App{pid}"),
        }
    }

    /// A tracker with a fake clock: `at(secs)` seconds after the start.
    struct Clock {
        tracker: ConnectionTracker,
        base: Instant,
    }

    impl Clock {
        fn new() -> Self {
            let base = Instant::now();
            Self {
                tracker: ConnectionTracker::new(),
                base,
            }
        }

        fn tick(
            &mut self,
            secs: u64,
            flows: &[FlowDelta],
            table: &[TableRow],
        ) -> (ConnectionCounts, ConnectionsFrame) {
            self.tick_with(secs, flows, table, |_, _| None, app)
        }

        fn tick_with(
            &mut self,
            secs: u64,
            flows: &[FlowDelta],
            table: &[TableRow],
            names: impl Fn(Pid, IpAddr) -> Option<String>,
            resolve: impl FnMut(Pid) -> AppInfo,
        ) -> (ConnectionCounts, ConnectionsFrame) {
            self.tracker.tick(
                flows,
                table,
                0,
                Duration::from_secs(1),
                self.base + Duration::from_secs(secs),
                1_700_000_000_000 + secs * 1000,
                names,
                resolve,
            )
        }
    }

    fn find(frame: &ConnectionsFrame, remote_port: u16) -> &Connection {
        frame
            .rows
            .iter()
            .find(|c| c.remote_port == Some(remote_port))
            .unwrap_or_else(|| panic!("no row for remote port {remote_port}"))
    }

    #[test]
    fn tcp_row_without_traffic_listed_with_zero_rate() {
        let mut c = Clock::new();
        let (counts, frame) = c.tick(0, &[], &[tcp_row(10, 50_000, "8.8.8.8", 443)]);

        assert_eq!(counts, ConnectionCounts { total: 1, apps: 1 });
        let row = &frame.rows[0];
        assert_eq!(row.state, ConnState::Established);
        assert_eq!(row.rate, Rate::default());
        assert_eq!(row.name, "App10");
        assert_eq!(row.remote_ip, Some(ip("8.8.8.8")));
    }

    #[test]
    fn rate_is_bytes_over_elapsed() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Tcp, 50_000, "8.8.8.8", 443);
        let (_, frame) = c.tracker.tick(
            &[flow(k, 3_000, 501)],
            &[tcp_row(10, 50_000, "8.8.8.8", 443)],
            0,
            Duration::from_secs(2),
            c.base,
            1,
            |_, _| None,
            app,
        );

        assert_eq!(
            frame.rows[0].rate,
            Rate {
                down_bps: 1_500,
                up_bps: 251, // 250.5 rounds up, as the per-app rates do
            }
        );
    }

    #[test]
    fn udp_flow_open_until_idle_then_closed_then_gone() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Udp, 7_000, "8.8.8.8", 7_091);
        let (counts, frame) = c.tick(0, &[flow(k, 100, 0)], &[]);
        assert_eq!(counts.total, 1);
        assert_eq!(frame.rows[0].state, ConnState::Open);

        let (counts, frame) = c.tick(29, &[], &[]);
        assert_eq!(counts.total, 1, "still open at 29 s");
        assert_eq!(frame.rows[0].state, ConnState::Open);
        assert_eq!(frame.rows[0].rate, Rate::default());

        let (counts, frame) = c.tick(31, &[], &[]);
        assert_eq!(counts.total, 0, "closed rows are not counted");
        assert_eq!(frame.rows[0].state, ConnState::Closed);

        let (_, frame) = c.tick(40, &[], &[]);
        assert_eq!(frame.rows.len(), 1, "kept 9 s after it showed closed");

        let (_, frame) = c.tick(41, &[], &[]);
        assert!(frame.rows.is_empty(), "gone at 41 s");
    }

    #[test]
    fn tcp_flow_missing_from_table_closes_after_grace() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Tcp, 50_000, "8.8.8.8", 443);
        c.tick(
            0,
            &[flow(k, 10, 10)],
            &[tcp_row(10, 50_000, "8.8.8.8", 443)],
        );

        // The table row is gone but the last packet was 4 s ago.
        let (counts, frame) = c.tick(4, &[], &[]);
        assert_eq!(counts.total, 1);
        assert_eq!(frame.rows[0].state, ConnState::Established);

        let (counts, frame) = c.tick(6, &[], &[]);
        assert_eq!(counts.total, 0);
        assert_eq!(frame.rows[0].state, ConnState::Closed);

        let (_, frame) = c.tick(15, &[], &[]);
        assert_eq!(frame.rows.len(), 1);
        let (_, frame) = c.tick(16, &[], &[]);
        assert!(frame.rows.is_empty());
    }

    #[test]
    fn idle_tcp_row_that_vanishes_shows_closed_for_ten_seconds() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Tcp, 50_000, "8.8.8.8", 443);
        let row = tcp_row(10, 50_000, "8.8.8.8", 443);
        c.tick(0, &[flow(k, 10, 10)], &[row]);
        // A keep-alive connection: open in the table, silent for 100 s.
        let (counts, _) = c.tick(100, &[], &[row]);
        assert_eq!(counts.total, 1);

        // Its table row disappears long after the last packet.
        let (counts, frame) = c.tick(101, &[], &[]);
        assert_eq!(counts.total, 0);
        assert_eq!(frame.rows[0].state, ConnState::Closed, "shown closed");

        let (_, frame) = c.tick(110, &[], &[]);
        assert_eq!(frame.rows.len(), 1, "still there 9 s after it closed");
        assert_eq!(frame.rows[0].state, ConnState::Closed);

        let (_, frame) = c.tick(111, &[], &[]);
        assert!(frame.rows.is_empty(), "gone 10 s after it closed");
    }

    #[test]
    fn tcp_table_row_that_vanishes_without_traffic_closes_at_once() {
        let mut c = Clock::new();
        c.tick(0, &[], &[tcp_row(10, 50_000, "8.8.8.8", 443)]);

        let (counts, frame) = c.tick(1, &[], &[]);

        assert_eq!(counts.total, 0);
        assert_eq!(frame.rows[0].state, ConnState::Closed);
    }

    #[test]
    fn listeners_listed_not_counted() {
        let mut c = Clock::new();
        let (counts, frame) = c.tick(
            0,
            &[],
            &[
                listener(10, Protocol::Tcp, 135),
                listener(11, Protocol::Udp, 5_353),
            ],
        );

        assert_eq!(counts, ConnectionCounts { total: 0, apps: 0 });
        assert_eq!(frame.rows.len(), 2);
        for row in &frame.rows {
            assert_eq!(row.state, ConnState::Listening);
            assert_eq!(row.remote_ip, None);
            assert_eq!(row.remote_port, None);
            assert_eq!(row.host, None);
            assert_eq!(row.scope, None);
        }
    }

    #[test]
    fn counts_total_and_apps() {
        let mut c = Clock::new();
        // A UDP flow that will be closed by t = 40.
        let old = key(12, Protocol::Udp, 9_000, "9.9.9.9", 9_000);
        c.tick(0, &[flow(old, 1, 1)], &[]);

        let udp = key(11, Protocol::Udp, 7_000, "8.8.4.4", 7_091);
        let (counts, frame) = c.tick(
            35,
            &[flow(udp, 5, 5)],
            &[
                tcp_row(10, 50_000, "8.8.8.8", 443),
                tcp_row(10, 50_001, "8.8.8.8", 80),
                listener(13, Protocol::Tcp, 135),
            ],
        );

        // 2 TCP rows (app 10) + 1 UDP flow (app 11); the listener and the
        // closed row are listed but not counted.
        assert_eq!(counts, ConnectionCounts { total: 3, apps: 2 });
        assert_eq!(frame.rows.len(), 5);
    }

    fn many_flows(n: u32, bytes_of: impl Fn(u32) -> u64) -> Vec<FlowDelta> {
        (0..n)
            .map(|i| {
                let remote = Ipv4Addr::new(8, (i >> 8) as u8, i as u8, 1).to_string();
                flow(key(10, Protocol::Tcp, 1_000, &remote, 443), bytes_of(i), 0)
            })
            .collect()
    }

    #[test]
    fn frame_caps_at_2000_dropping_closed_then_listening_then_idlest() {
        // Scenario 1: 1,500 open, 600 listeners, 300 closed = 2,400 rows.
        // The 300 closed go first, then 100 listeners.
        let mut c = Clock::new();
        let closing: Vec<FlowDelta> = (0..300u16)
            .map(|i| flow(key(11, Protocol::Udp, 20_000 + i, "9.9.9.9", 9), 1, 1))
            .collect();
        c.tick(0, &closing, &[]);
        let open = many_flows(1_500, |i| u64::from(i) + 1);
        let listeners: Vec<TableRow> = (0..600u16)
            .map(|i| listener(12, Protocol::Udp, 30_000 + i))
            .collect();
        let (counts, frame) = c.tick(35, &open, &listeners);

        assert_eq!(counts.total, 1_500);
        assert_eq!(frame.rows.len(), MAX_CONNECTION_ROWS);
        assert_eq!(frame.omitted, 400);
        assert!(frame.rows.iter().all(|r| r.state != ConnState::Closed));
        let listening = frame
            .rows
            .iter()
            .filter(|r| r.state == ConnState::Listening)
            .count();
        assert_eq!(listening, 500);

        // Scenario 2: 2,100 open rows and 50 listeners. Every listener goes,
        // then the 100 idlest open rows; the busiest are kept, in order.
        let mut c = Clock::new();
        let open = many_flows(2_100, |i| u64::from(i) + 1);
        let listeners: Vec<TableRow> = (0..50u16)
            .map(|i| listener(12, Protocol::Udp, 30_000 + i))
            .collect();
        let (counts, frame) = c.tick(0, &open, &listeners);

        assert_eq!(counts.total, 2_100);
        assert_eq!(frame.rows.len(), MAX_CONNECTION_ROWS);
        assert_eq!(frame.omitted, 150);
        assert!(frame.rows.iter().all(|r| r.state != ConnState::Listening));
        let rates: Vec<u64> = frame.rows.iter().map(|r| r.rate.down_bps).collect();
        assert_eq!(rates[0], 2_100);
        assert_eq!(*rates.last().unwrap(), 101, "the 100 idlest were cut");
        assert!(rates.windows(2).all(|w| w[0] >= w[1]), "busiest first");
    }

    #[test]
    fn rows_sort_busiest_first_then_older_first() {
        let mut c = Clock::new();
        c.tick(0, &[], &[tcp_row(10, 1, "8.8.8.1", 1)]);
        let (_, frame) = c.tick(
            1,
            &[flow(key(10, Protocol::Tcp, 2, "8.8.8.2", 2), 50, 0)],
            &[
                tcp_row(10, 1, "8.8.8.1", 1),
                tcp_row(10, 2, "8.8.8.2", 2),
                tcp_row(10, 3, "8.8.8.3", 3),
            ],
        );

        let ports: Vec<u16> = frame.rows.iter().filter_map(|r| r.remote_port).collect();
        // Busiest first; the idle pair is ordered older (port 1) first.
        assert_eq!(ports, [2, 1, 3]);
    }

    #[test]
    fn before_start_marks_rows_seen_on_first_tick() {
        let mut c = Clock::new();
        c.tick(0, &[], &[tcp_row(10, 50_000, "8.8.8.8", 443)]);
        let (_, frame) = c.tick(
            1,
            &[],
            &[
                tcp_row(10, 50_000, "8.8.8.8", 443),
                tcp_row(10, 50_001, "8.8.4.4", 443),
            ],
        );

        let old = frame
            .rows
            .iter()
            .find(|r| r.remote_ip == Some(ip("8.8.8.8")))
            .unwrap();
        let new = frame
            .rows
            .iter()
            .find(|r| r.remote_ip == Some(ip("8.8.4.4")))
            .unwrap();
        assert!(old.before_start);
        assert_eq!(old.first_seen_ms, 1_700_000_000_000);
        assert!(!new.before_start);
        assert_eq!(new.first_seen_ms, 1_700_000_001_000);
    }

    #[test]
    fn pid_change_re_resolves_app() {
        let mut c = Clock::new();
        let owner = Cell::new("Chrome");
        let resolve = |_pid: Pid| AppInfo {
            app: AppId(format!(r"c:\{}.exe", owner.get())),
            name: owner.get().to_owned(),
        };
        let table = [tcp_row(10, 50_000, "8.8.8.8", 443)];

        let (_, frame) = c.tick_with(0, &[], &table, |_, _| None, resolve);
        assert_eq!(frame.rows[0].name, "Chrome");

        // PID 10 exits and is reused by another program; the same socket
        // pair cannot belong to the old app any more.
        owner.set("Steam");
        let (counts, frame) = c.tick_with(1, &[], &table, |_, _| None, resolve);
        assert_eq!(frame.rows[0].name, "Steam");
        assert_eq!(frame.rows[0].app, AppId(r"c:\Steam.exe".into()));
        assert_eq!(counts.apps, 1);

        // The table now says another PID owns the socket: a new row with
        // its own app, and the old PID's row closes.
        let moved = [tcp_row(20, 50_000, "8.8.8.8", 443)];
        let (counts, frame) = c.tick_with(
            2,
            &[],
            &moved,
            |_, _| None,
            |pid| AppInfo {
                app: AppId(format!(r"c:\pid{pid}.exe")),
                name: format!("Pid{pid}"),
            },
        );
        assert_eq!(counts.total, 1);
        let open = frame
            .rows
            .iter()
            .find(|r| r.state != ConnState::Closed)
            .unwrap();
        assert_eq!((open.pid, open.name.as_str()), (20, "Pid20"));
        let closed = frame
            .rows
            .iter()
            .find(|r| r.state == ConnState::Closed)
            .unwrap();
        assert_eq!(closed.pid, 10);
    }

    #[test]
    fn pid_resolved_once_per_tick() {
        let mut c = Clock::new();
        let calls = Cell::new(0);
        let table: Vec<TableRow> = (0..50u16)
            .map(|i| tcp_row(10, 50_000 + i, "8.8.8.8", 443 + i))
            .collect();
        c.tick_with(
            0,
            &[],
            &table,
            |_, _| None,
            |pid| {
                calls.set(calls.get() + 1);
                app(pid)
            },
        );
        assert_eq!(calls.get(), 1);
        c.tick_with(
            1,
            &[],
            &table,
            |_, _| None,
            |pid| {
                calls.set(calls.get() + 1);
                app(pid)
            },
        );
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn scope_and_host_filled() {
        let mut c = Clock::new();
        let table = [
            tcp_row(10, 50_000, "203.0.113.40", 443),
            tcp_row(10, 50_001, "192.168.1.20", 445),
            tcp_row(10, 50_002, "100.64.1.1", 80),
        ];
        let (_, frame) = c.tick_with(
            0,
            &[],
            &table,
            |pid, ip| {
                assert_eq!(pid, 10);
                (ip == "203.0.113.40".parse::<IpAddr>().unwrap())
                    .then(|| "cdn.steamcontent.com".to_owned())
            },
            app,
        );

        let net = find(&frame, 443);
        assert_eq!(net.scope, Some(Scope::Internet));
        assert_eq!(net.host.as_deref(), Some("cdn.steamcontent.com"));
        let lan = find(&frame, 445);
        assert_eq!(lan.scope, Some(Scope::Local));
        assert_eq!(lan.host, None);
        assert_eq!(find(&frame, 80).scope, Some(Scope::Local), "CGNAT is local");
    }

    #[test]
    fn host_looked_up_at_most_once_per_row_per_tick() {
        let mut c = Clock::new();
        let table = [
            tcp_row(10, 50_000, "203.0.113.40", 443),
            tcp_row(10, 50_001, "203.0.113.41", 443),
            listener(10, Protocol::Tcp, 135),
        ];
        let calls = RefCell::new(Vec::new());
        let names = |pid: Pid, ip: IpAddr| {
            calls.borrow_mut().push((pid, ip));
            (ip == "203.0.113.40".parse::<IpAddr>().unwrap()).then(|| "a.example".to_owned())
        };

        c.tick_with(0, &[], &table, names, app);
        assert_eq!(calls.borrow().len(), 2, "no lookup for the listener");

        calls.borrow_mut().clear();
        let (_, frame) = c.tick_with(1, &[], &table, names, app);
        // The named row keeps its name; only the unnamed one is asked again.
        assert_eq!(calls.borrow().len(), 1);
        assert_eq!(find(&frame, 443).host.as_deref().map(str::len), Some(9));
    }

    #[test]
    fn untracked_is_passed_on() {
        let mut c = Clock::new();
        let (_, frame) = c.tracker.tick(
            &[],
            &[],
            77,
            Duration::from_secs(1),
            c.base,
            1,
            |_, _| None,
            app,
        );

        assert_eq!(frame.untracked, 77);
        assert_eq!(frame.omitted, 0);
    }

    #[test]
    fn live_ips_are_open_remote_addresses() {
        let mut c = Clock::new();
        let old = key(12, Protocol::Udp, 9_000, "9.9.9.9", 9_000);
        c.tick(0, &[flow(old, 1, 1)], &[]);
        c.tick(
            35,
            &[],
            &[
                tcp_row(10, 50_000, "8.8.8.8", 443),
                listener(10, Protocol::Tcp, 135),
            ],
        );

        let live = c.tracker.live_ips();

        assert_eq!(live, HashSet::from([ip("8.8.8.8")]));
    }

    #[test]
    fn mapped_table_addresses_are_canonical() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Tcp, 50_000, "1.2.3.4", 443);
        c.tick(
            0,
            &[flow(k, 1, 1)],
            &[tcp_row(10, 50_000, "::ffff:1.2.3.4", 443)],
        );

        let (counts, frame) = c.tick(1, &[], &[tcp_row(10, 50_000, "::ffff:1.2.3.4", 443)]);

        assert_eq!(counts.total, 1, "flow and table row are one connection");
        assert_eq!(frame.rows.len(), 1);
        assert_eq!(c.tracker.live_ips(), HashSet::from([ip("1.2.3.4")]));
    }

    #[test]
    fn time_wait_rows_are_not_listed() {
        let mut c = Clock::new();
        let mut row = tcp_row(0, 50_000, "8.8.8.8", 443);
        row.state = Some(TableState::TimeWait);

        let (counts, frame) = c.tick(0, &[], &[row]);

        assert_eq!(counts.total, 0);
        assert!(frame.rows.is_empty());
    }

    #[test]
    fn a_closed_row_that_carries_traffic_again_is_a_new_connection() {
        let mut c = Clock::new();
        let k = key(10, Protocol::Udp, 7_000, "8.8.8.8", 7_091);
        c.tick(0, &[flow(k, 1, 1)], &[]);
        let (_, frame) = c.tick(31, &[], &[]);
        assert_eq!(frame.rows[0].state, ConnState::Closed);

        let (counts, frame) = c.tick(33, &[flow(k, 1, 1)], &[]);

        assert_eq!(counts.total, 1);
        assert_eq!(frame.rows[0].state, ConnState::Open);
        assert_eq!(frame.rows[0].first_seen_ms, 1_700_000_033_000);
    }

    #[test]
    fn tracked_rows_are_bounded() {
        let mut c = Clock::new();
        let flows = many_flows(MAX_TRACKED_ROWS as u32, |_| 1);
        let (_, frame) = c.tick(0, &flows, &[]);
        assert_eq!(frame.untracked, 0);
        assert_eq!(c.tracker.rows.len(), MAX_TRACKED_ROWS);

        let extra: Vec<FlowDelta> = (0..100u16)
            .map(|i| flow(key(10, Protocol::Udp, 2_000 + i, "9.9.9.9", 9), 1, 1))
            .collect();
        let (_, frame) = c.tick(1, &extra, &[]);

        assert_eq!(c.tracker.rows.len(), MAX_TRACKED_ROWS);
        assert_eq!(frame.untracked, 100);
    }

    #[test]
    fn long_text_is_capped_in_the_frame() {
        let mut c = Clock::new();
        let long = "x".repeat(5_000);
        let (_, frame) = c.tick_with(
            0,
            &[],
            &[tcp_row(10, 50_000, "8.8.8.8", 443)],
            |_, _| Some("h".repeat(400)),
            |_| AppInfo {
                app: AppId(long.clone()),
                name: long.clone(),
            },
        );

        let row = &frame.rows[0];
        assert_eq!(row.app.0.chars().count(), MAX_PATH_CHARS);
        assert_eq!(row.name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(row.host.as_ref().unwrap().chars().count(), MAX_HOST_CHARS);
    }

    /// Fake source whose table read can fail, leaving partial rows behind.
    struct FakeSource {
        table: Vec<TableRow>,
        fail: bool,
    }

    impl ConnectionSource for FakeSource {
        fn drain_flows(&mut self, _out: &mut Vec<FlowDelta>) -> sluice_core::Result<u32> {
            Ok(0)
        }

        fn table(&mut self, out: &mut Vec<TableRow>) -> sluice_core::Result<()> {
            out.extend(self.table.iter().take(1).copied()); // partial rows
            if self.fail {
                return Err(sluice_core::Error::Backend("table failed".into()));
            }
            out.extend(self.table.iter().skip(1).copied());
            Ok(())
        }

        fn host_name(&self, _pid: Pid, _ip: IpAddr) -> Option<String> {
            None
        }
    }

    #[test]
    fn failed_table_read_keeps_flows_open() {
        let mut c = Clock::new();
        let mut source = FakeSource {
            table: vec![
                tcp_row(10, 50_000, "8.8.8.8", 443),
                tcp_row(10, 50_001, "8.8.4.4", 443),
                listener(10, Protocol::Tcp, 135),
            ],
            fail: false,
        };
        let mut cache = TableCache::new();
        let t0 = c.base;
        let rows = cache.refresh(&mut source, t0).to_vec();
        let (counts, _) = c.tick(0, &[], &rows);
        assert_eq!(counts.total, 2);

        // Idle connections (no traffic) must survive a failed read, which
        // must not look like "no sockets". The partial row it left behind
        // must not leak in either.
        source.fail = true;
        for secs in 1..=70 {
            let rows = cache.refresh(&mut source, t0 + Duration::from_secs(secs));
            assert_eq!(rows.len(), 3, "the previous table is kept");
            let rows = rows.to_vec();
            let (counts, frame) = c.tick(secs, &[], &rows);
            assert_eq!(counts.total, 2, "still open at {secs} s");
            assert_eq!(frame.rows.len(), 3);
        }

        // When reads work again the table is replaced.
        source.fail = false;
        source.table.truncate(1);
        let rows = cache
            .refresh(&mut source, t0 + Duration::from_secs(71))
            .to_vec();
        assert_eq!(rows.len(), 1);
        let (counts, _) = c.tick(71, &[], &rows);
        assert_eq!(counts.total, 1);
    }

    #[test]
    fn flow_buffer_matches_the_capture_table() {
        #[cfg(windows)]
        assert_eq!(FLOW_BUFFER, sluice_capture_win::flows::FLOW_CAPACITY);
    }

    /// Prints how long a tick takes with about 2,000 flows (run with
    /// `--nocapture`); the bound is only a guard against a blow-up.
    #[test]
    fn tick_with_2000_flows_is_fast() {
        let mut c = Clock::new();
        let flows = many_flows(2_000, |i| u64::from(i) * 100);
        let table: Vec<TableRow> = (0..2_000u32)
            .map(|i| {
                let remote = Ipv4Addr::new(8, (i >> 8) as u8, i as u8, 1).to_string();
                tcp_row(10, 1_000, &remote, 443)
            })
            .collect();
        c.tick(0, &flows, &table);

        let runs: u32 = 20;
        let start = Instant::now();
        for secs in 1..=u64::from(runs) {
            let (_, frame) = c.tick_with(secs, &flows, &table, |_, _| None, app);
            assert!(frame.rows.len() >= 2_000 - 1);
        }
        let per_tick = start.elapsed() / runs;
        eprintln!("tick with ~2,000 flows: {per_tick:?}");
        assert!(per_tick < Duration::from_millis(100), "{per_tick:?}");
    }
}
