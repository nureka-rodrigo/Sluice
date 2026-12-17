# Connections Screen Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A live Connections screen with per-connection rates and host names from Windows DNS events, plus an Active connections card on the dashboard.

**Architecture:** The ETW capture already sees every packet. It now also keeps a fixed-capacity per-flow table (local port + remote address + port). A second ETW provider (DNS-Client) feeds an IP-to-name cache, and the TCP/UDP owner tables give state and listeners. A daemon `ConnectionTracker` merges the three each tick into rows. Rows stream to clients on a separate subscription (protocol 3); the snapshot carries only the counts. The GUI opens that stream only while the Connections screen is shown.

**Tech Stack:** Rust (ferrisetw, windows-sys 0.61, tokio), Tauri 2, SolidJS, TypeScript, `node --test`.

**Spec:** `docs/superpowers/specs/2026-12-17-connections-design.md` (incl. "Builder check answers"); parent `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`.

## Global Constraints

- MSRV 1.89. Gate before every commit: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm --dir app build`, `pnpm --dir app test`.
- No new crates or npm packages. New `windows-sys` *features* are fine (same crate, no download). If something truly needs a download, stop and report: downloads happen only 00:00–07:00.
- No allocation on the ETW Kernel-Network event path in steady state. The flow table is preallocated.
- Daemon footprint budget: <30 MB RAM, <1% CPU idle with ~50 apps.
- Local only: no network calls from Sluice. No reverse DNS.
- Rates on screen are in bits/s via `formatRate` (bytes/s in, `bps…Tbps` out). IPC rates stay bytes/s.
- UI: M3 tokens from `theme.css` only, fixed-width number columns (`col.col-num`), WCAG AA, keyboard reachable, `prefers-reduced-motion` honoured. Pure modules imported by node tests must not import Solid or uPlot.
- Files valid UTF-8. Never write files with PowerShell `Set-Content`/`Out-File`.
- Commits: conventional style, no AI trailer or attribution line.
- Values pinned by the spec: flow cap **8,192**; frame cap **2,000 rows**; UDP idle **30 s**; TCP grace **5 s**; closed rows kept **10 s**; name age **24 h**; `100.64.0.0/10` is Local network; `TIME_WAIT` never listed; listeners listed, not counted.

## Review Focus

1. **A flood of flows** (port scan, torrent, many UDP peers) fills the table. The daemon must stay within budget, per-app rates must stay right, and `untracked` must rise. → Task 3 test `flow_table_full_counts_untracked`.
2. **PID reuse or exited processes:** a row must not show another app's name once the PID is reused. The resolver's (PID, creation time) cache handles this; the tracker must re-resolve when the table row's PID changes. → Task 6 test `pid_change_re_resolves_app`.
3. **DNS answers with CNAME chains, IPv6 and v4-mapped addresses** (`::ffff:1.2.3.4`) must map every A/AAAA answer IP to the queried name, normalising mapped IPv6 to IPv4. → Task 5 test `parse_results_cname_v6_mapped`.
4. **The service restarts while the Connections screen is open.** The stream must reconnect, and the screen must show "service not running" in between, not a frozen list. → Task 8 test `connections_stream_reconnects`, Task 9 disconnected state.
5. **Very long host names and IPv6 addresses** must not widen the table or push number columns. They ellipsize, with the full value in `title`. → Task 9 CSS contract test `connections_host_ellipsis`.

---

### Task 1: IPC protocol 3

**Files:**
- Modify: `crates/sluice-ipc/src/lib.rs`, `crates/sluice-ipc/src/client.rs`
- Modify (compile fixes only): `crates/sluice-daemon/src/*`, `crates/sluice-cli/src/*`, `app/src-tauri/src/daemon.rs`

**Interfaces — Produces:**
```rust
pub const PROTOCOL_VERSION: u32 = 3;
pub const MAX_CONNECTION_ROWS: usize = 2_000;
#[derive(Default, ..)] pub struct ConnectionCounts { pub total: u32, pub apps: u32 }
// Snapshot gains: pub connections: ConnectionCounts
#[serde(rename_all = "snake_case")] pub enum Transport { Tcp, Udp }
#[serde(rename_all = "snake_case")] pub enum Scope { Internet, Local }
#[serde(rename_all = "snake_case")]
pub enum ConnState { Established, SynSent, SynReceived, FinWait1, FinWait2, CloseWait, Closing, LastAck, Listening, Open /* UDP with traffic */, Closed }
pub struct Connection {
    pub app: AppId, pub name: String, pub pid: Pid,
    pub transport: Transport, pub state: ConnState,
    pub local_port: u16,
    pub remote_ip: Option<IpAddr>, pub remote_port: Option<u16>,   // None for listeners
    pub host: Option<String>, pub scope: Option<Scope>,           // None for listeners
    pub rate: Rate,                     // bytes/s, sluice_core::Rate
    pub first_seen_ms: u64, pub before_start: bool,
}
pub struct ConnectionsFrame { pub unix_ms: u64, pub rows: Vec<Connection>, pub omitted: u32, pub untracked: u32 }
// Request::SubscribeConnections   (one-way after it, like Subscribe)
// Response::Connections { frame: ConnectionsFrame }
// client.rs:
pub async fn subscribe_connections() -> Result<ConnectionStream<ClientConnection>, ClientError>;
pub async fn subscribe_connections_over<S>(stream: S) -> Result<ConnectionStream<S>, ClientError>;
impl ConnectionStream<S> { pub async fn next(&mut self) -> Result<ConnectionsFrame, ClientError> }
```

- [ ] **Step 1: Write failing tests** in `lib.rs` and `client.rs`:
  - `subscribe_connections_json`: `serde_json::to_string(&Request::SubscribeConnections)` == `{"type":"subscribe_connections"}`.
  - `connection_round_trips`: a listener row (`remote_ip: None`) and an established IPv6 row both survive JSON encode and decode unchanged.
  - `max_connection_frame_fits`: 2,000 rows with the longest realistic values (253-char host, full IPv6, 260-char app path, `u64::MAX` rates) encode to at most `MAX_FRAME`.
  - `snapshot_has_connection_counts`: `Snapshot::default().connections == ConnectionCounts { total: 0, apps: 0 }`.
  - `connections_stream_reads_frames` (client, over `tokio::io::duplex`): handshake, then `SubscribeConnections`; two `Connections` frames are read in order; then EOF gives `ClientError::Disconnected`.
- [ ] **Step 2:** Run `cargo test -p sluice-ipc`. Expected: FAIL (types missing).
- [ ] **Step 3: Implement the types and the client.**
  - Bump `PROTOCOL_VERSION` to 3.
  - Doc comments: rates in bytes/s; `omitted` = rows cut by the 2,000 cap; `untracked` = flows the full flow table could not hold this tick.
  - Fix compile errors elsewhere with defaults only.
  - The daemon answers `SubscribeConnections` with `Response::Error { message: "not supported yet" }` until Task 7.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ipc): protocol 3 with connection rows and counts`.

### Task 2: Core types: scope and the connection source seam

**Files:**
- Create: `crates/sluice-core/src/net.rs`
- Modify: `crates/sluice-core/src/lib.rs`, `crates/sluice-core/src/traits.rs`, `crates/sluice-capture-linux/src/lib.rs`

**Interfaces — Produces:**
```rust
// sluice_core::net
pub fn is_local_network(ip: IpAddr) -> bool;          // RFC1918, 100.64/10, 169.254/16, fc00::/7, fe80::/10, multicast, 255.255.255.255; v4-mapped v6 judged as v4
pub fn canonical(ip: IpAddr) -> IpAddr;               // ::ffff:a.b.c.d -> a.b.c.d, else unchanged
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FlowKey { pub pid: Pid, pub protocol: Protocol, pub local_port: u16, pub remote_ip: IpAddr, pub remote_port: u16 }
pub struct FlowDelta { pub key: FlowKey, pub down: u64, pub up: u64 }
pub enum TableState { Listen, SynSent, SynReceived, Established, FinWait1, FinWait2, CloseWait, Closing, LastAck, TimeWait, DeleteTcb, Closed }
pub struct TableRow { pub pid: Pid, pub protocol: Protocol, pub local_port: u16, pub remote: Option<(IpAddr, u16)>, pub state: Option<TableState> /* None for UDP */ }
// traits.rs
pub trait ConnectionSource: Send {
    /// Flow byte deltas since the last call; returns the number of flows the table could not hold.
    fn drain_flows(&mut self, out: &mut Vec<FlowDelta>) -> Result<u32>;
    /// Current TCP and UDP owner tables.
    fn table(&mut self, out: &mut Vec<TableRow>) -> Result<()>;
    /// Name an app looked up for `ip` (by `pid` first, then any app), if known.
    fn host_name(&self, pid: Pid, ip: IpAddr) -> Option<String>;
    /// Age out names; `live` are IPs with a live flow, whose names are kept. Default: nothing.
    fn expire_names(&mut self, _live: &HashSet<IpAddr>) {}
}
```

- [ ] **Step 1: Write failing tests** in `net.rs`:
  - `local_network_ranges`: `true` for `10.1.2.3`, `172.16.0.1`, `172.31.255.255`, `192.168.1.1`, `100.64.0.1`, `100.127.255.255`, `169.254.9.9`, `224.0.0.251`, `239.255.255.250`, `255.255.255.255`, `fe80::1`, `fd12::1`, `ff02::fb`, `::ffff:192.168.0.1`.
  - `internet_ranges`: `false` for `8.8.8.8`, `172.32.0.1`, `100.128.0.1`, `2606:4700::1111`, `::ffff:1.1.1.1`.
  - `canonical_unmaps_v4`: `canonical("::ffff:1.2.3.4") == "1.2.3.4"`; `canonical("2001:db8::1")` is unchanged.
- [ ] **Step 2:** Run `cargo test -p sluice-core net`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Linux: an `EmptyConnections` struct implementing `ConnectionSource` with empty results and `Ok(0)`.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(core): connection source seam and LAN/WAN scope`.

### Task 3: Per-flow bytes from ETW

**Files:**
- Create: `crates/sluice-capture-win/src/flows.rs`
- Modify: `crates/sluice-capture-win/src/events.rs`, `crates/sluice-capture-win/src/lib.rs`

**Interfaces:**
- Consumes: `FlowKey`, `FlowDelta`, `canonical` (Task 2).
- Produces:
  - `pub const FLOW_CAPACITY: usize = 8_192;`
  - `pub struct FlowTable` with `fn add(&self, key: FlowKey, direction: Direction, bytes: u64)` (no allocation) and `fn drain_into(&self, out: &mut Vec<FlowDelta>) -> u32` (returns untracked count and resets it).
  - `Transfer` gains `sport: u16, dport: u16`.
  - `pub fn remote_end(direction: Direction, t: &Transfer) -> (IpAddr, u16, u16 /* local port */)`.

- [ ] **Step 1: Confirm the event semantics on a live machine** (elevated terminal; best-effort; report if not possible).
  - Write a throwaway example under the scratchpad (not committed). It logs the raw `saddr/sport/daddr/dport` of TCP send and receive events for one PID.
  - Run `curl https://example.com` and compare with `netstat -ano`.
  - Record which fields are remote for send and for receive. Turn the observed bytes into the test fixtures in Step 2.
  - If it can't be run, use the manifest's documented meaning: `daddr`/`dport` = remote for every send/receive event. Say so in the report.
- [ ] **Step 2: Write failing tests.**
  - `events.rs`:
    - `read_transfer_reads_ports`: a v4 and a v6 payload with `dport` then `sport` (u16 network order) after `saddr` give the right ports. The layout check compares them with the schema parser too.
    - `remote_end_send_and_receive`: built from the Step 1 fixtures.
  - `flows.rs`:
    - `flows_sum_per_key_and_drain`.
    - `flow_table_full_counts_untracked`: add 8,192 distinct keys, then 10 more. Draining returns 8,192 deltas and `untracked == 10`. The next drain returns `untracked == 0`.
    - `flow_table_does_not_grow`: capacity is unchanged after 100,000 adds over 8,192 keys.
- [ ] **Step 3: Implement.**
  - `FlowTable` is a `Mutex` over a `HashMap` created `with_capacity(FLOW_CAPACITY)`. A new key is inserted only while `len < FLOW_CAPACITY`, so it never reallocates; drain keeps the capacity.
  - Hook it into `Shared::on_event` beside the existing accumulator. The per-app accumulator is unchanged. Keys use `canonical` addresses.
  - Add `EtwCapture::connection_source(&self) -> EtwConnections`. `EtwConnections` holds a clone of the `Arc<Shared>` and implements `ConnectionSource`, so the daemon owns the capture and the connection source separately. Once the `EtwCapture` is dropped, the ETW session stops and the handle sees no new data.
  - This task implements `drain_flows`. `table` returns `Ok(())` and `host_name` returns `None` until Tasks 4 and 5 fill them in.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(capture-win): per-flow byte counts with remote ports`.

### Task 4: TCP/UDP owner tables

**Files:**
- Create: `crates/sluice-capture-win/src/tables.rs`
- Modify: `crates/sluice-capture-win/Cargo.toml` (add `windows-sys` features `Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock`), `crates/sluice-capture-win/src/lib.rs`

**Interfaces — Produces:**
- `pub fn read_tables(out: &mut Vec<TableRow>) -> sluice_core::Result<()>`: calls `GetExtendedTcpTable`/`GetExtendedUdpTable` for `AF_INET` and `AF_INET6` with `TCP_TABLE_OWNER_PID_ALL`/`UDP_TABLE_OWNER_PID`. The buffer grows on `ERROR_INSUFFICIENT_BUFFER` and is kept between calls.
- Pure helpers, tested without the OS:
  - `fn tcp_state(dw: u32) -> TableState`.
  - `fn tcp4_row(r: &MIB_TCPROW_OWNER_PID) -> TableRow`, plus its v6 and UDP counterparts. Ports are converted from network order.
- `TIME_WAIT` rows are skipped. `0.0.0.0`/`::` remote means `remote: None`.

- [ ] **Step 1: Write failing tests.**
  - `tcp_state_maps_all`: values 1–12 map to their `TableState`s.
  - `tcp4_row_converts_ports_and_addrs`: a constructed row with local port bytes `[0x01,0xBB,0,0]` gives 443, and the remote address comes out as stored.
  - `listener_has_no_remote`.
  - `time_wait_skipped`.
  - `read_tables_lists_own_listener` (Windows only): bind a `std::net::TcpListener` on `127.0.0.1:0`. `read_tables` contains a row with this PID, that port and `Listen`. Needs no admin.
- [ ] **Step 2:** Run `cargo test -p sluice-capture-win tables`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - `EtwCapture::table` calls `read_tables`.
  - Loopback rows (`127.0.0.0/8`, `::1` remote) are dropped, matching ETW's loopback rule. Loopback listeners stay, as they are local services.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(capture-win): read TCP and UDP owner tables`.

### Task 5: Host names from DNS-Client events

**Files:**
- Create: `crates/sluice-capture-win/src/dns.rs`
- Modify: `crates/sluice-capture-win/src/lib.rs`

**Interfaces — Produces:**
- `pub fn parse_results(s: &str, out: &mut Vec<IpAddr>)`. It parses the DNS-Client `QueryResults` string: entries separated by `;`, each an address or `type:  N name`, the type entries skipped. v4-mapped addresses are made canonical.
- `pub struct NameCache` with:
  - `fn insert(&mut self, pid: Pid, name: &str, ips: &[IpAddr], now: Instant)`;
  - `fn get(&self, pid: Pid, ip: IpAddr) -> Option<&str>`: the (pid, ip) entry first, then any pid;
  - `fn expire(&mut self, now: Instant, live: &HashSet<IpAddr>)`.
- `pub const NAME_CAPACITY: usize = 4_096; pub const NAME_TTL: Duration = Duration::from_secs(24 * 3600);`

- [ ] **Step 1: Write failing tests.**
  - `parse_results_cname_v6_mapped`: `"type:  5 edge.example.net;::ffff:93.184.216.34;2606:2800:220:1::248;"` gives `[93.184.216.34, 2606:2800:220:1::248]`.
  - `parse_results_ignores_garbage`.
  - `cache_prefers_pid_then_any`: pid 10 resolved `a.com` → X and pid 20 resolved `b.com` → X. `get(10, X) == "a.com"`, `get(20, X) == "b.com"`, `get(30, X)` is the latest.
  - `cache_expires_after_ttl_unless_live`.
  - `cache_capacity_evicts_oldest`.
- [ ] **Step 2:** Run `cargo test -p sluice-capture-win dns`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Add the `Microsoft-Windows-DNS-Client` provider (GUID `1C95126E-7EEA-49A9-A3FE-A378B03DDB4D`) to the same `UserTrace`. Handle the query-completed event (id **3008**; read `QueryName`, `QueryStatus`, `QueryResults` with the schema parser) only when `QueryStatus == 0`. The PID comes from the event header.
  - The cache is behind a `Mutex` in `Shared`. Allocation is fine here: DNS events are rare.
  - `EtwConnections::host_name` reads it, and `EtwConnections::expire_names` ages it.
  - If the provider can't be enabled, log once and carry on without names.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(capture-win): host names from Windows DNS events`.

### Task 6: Connection tracker in the daemon

**Files:**
- Create: `crates/sluice-daemon/src/connections.rs`
- Modify: `crates/sluice-daemon/src/main.rs`

**Interfaces:**
- Consumes: Tasks 1–5.
- Produces:
```rust
pub struct ConnectionTracker { /* rows keyed by FlowKey (listeners keyed with remote 0.0.0.0:0) */ }
impl ConnectionTracker {
    pub fn new(started: Instant) -> Self;
    /// One tick. `names(pid, ip)` and `resolve(pid)` are injected for tests.
    pub fn tick(&mut self, flows: &[FlowDelta], table: &[TableRow], untracked: u32,
                elapsed: Duration, now: Instant, unix_ms: u64,
                names: impl Fn(Pid, IpAddr) -> Option<String>,
                resolve: impl FnMut(Pid) -> AppInfo) -> (ConnectionCounts, ConnectionsFrame);
    pub fn live_ips(&self) -> HashSet<IpAddr>;
}
pub const UDP_IDLE: Duration = Duration::from_secs(30);
pub const TCP_GRACE: Duration = Duration::from_secs(5);
pub const CLOSED_KEEP: Duration = Duration::from_secs(10);
```

- [ ] **Step 1: Write failing tests** (pure; fake clock via `Instant` arithmetic):
  - `tcp_row_without_traffic_listed_with_zero_rate`.
  - `rate_is_bytes_over_elapsed`.
  - `udp_flow_open_until_idle_then_closed_then_gone`: still open at 29 s, closed at 31 s, gone at 41 s.
  - `tcp_flow_missing_from_table_closes_after_grace`.
  - `listeners_listed_not_counted`.
  - `counts_total_and_apps`: 3 open flows across 2 apps plus 1 listener plus 1 closed row → `{ total: 3, apps: 2 }`.
  - `frame_caps_at_2000_dropping_closed_then_listening_then_idlest`: `omitted` is the number cut, and the busiest rows are kept.
  - `before_start_marks_rows_seen_on_first_tick`.
  - `pid_change_re_resolves_app`.
  - `scope_and_host_filled`: an internet row gets its name from `names`; a LAN row gets `Scope::Local`.
- [ ] **Step 2:** Run `cargo test -p sluice-daemon connections`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Rows sort busiest first (down + up), tie-broken by `first_seen` (older first).
  - Wire it into `main.rs`:
    - `platform()` also returns a `Box<dyn ConnectionSource>`. On Windows that is `capture.connection_source()` (Task 3); on Linux it is `EmptyConnections`.
    - Each tick: `drain_flows`, `table`, then `tracker.tick`. Set `snapshot.connections = counts`, and publish the frame on a new `watch::Sender<ConnectionsFrame>`.
    - Call `source.expire_names(&tracker.live_ips())` each tick.
    - If the table read fails, log once per minute and use an empty table.
  - Measure:
    - log the time the tick takes (debug) and check it is well under 1 ms idle;
    - record the RAM at idle and with ~2,000 flows in the report.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): track connections and count them in the snapshot`.

### Task 7: Serve the connection stream

**Files:**
- Modify: `crates/sluice-daemon/src/server.rs`, `crates/sluice-daemon/src/main.rs`

**Interfaces:**
- `run(listener, snapshots, connections: watch::Receiver<ConnectionsFrame>)` and `serve_client(stream, snapshots, connections)`.
- `Request::SubscribeConnections` makes the stream one-way, like `Subscribe`.

- [ ] **Step 1: Write failing tests** (extend the existing duplex tests):
  - `subscribe_connections_streams_each_change`.
  - `connections_subscriber_that_sends_data_is_dropped`.
  - `connections_subscriber_that_never_reads_is_dropped` (same rule as snapshots).
  - `snapshot_and_connections_subscribers_coexist`.
  - The existing `seventeenth_client_rejected` still passes.
- [ ] **Step 2:** Run `cargo test -p sluice-daemon server`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Generalise `stream_snapshots` into one helper over any `watch::Receiver<T>` plus a `fn(T) -> Response`. Don't duplicate it.
  - Remove the Task 1 "not supported yet" reply.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): stream connections to subscribers`.

### Task 8: Tauri bridge

**Files:**
- Modify: `app/src-tauri/src/daemon.rs`, `app/src-tauri/src/main.rs`

**Interfaces — Produces:**
- Tauri commands `connections_start()` and `connections_stop()`.
- While started, a task runs `subscribe_connections`, emits each frame as event `"connections"` (`ConnectionsFrame` JSON), and on error waits 1 s and reconnects until stopped.
- Start is idempotent. Stop aborts the task.
- The snapshot stream and `daemon-status` are unchanged.

- [ ] **Step 1: Write failing tests.**
  - `connections_task_start_stop_idempotent`: a fake subscribe function injected behind a small trait or closure. Two starts make one task, and stop ends it.
  - `connections_stream_reconnects`: the fake fails once, then yields frames; the frames are emitted after the retry.
- [ ] **Step 2:** Run `cargo test -p sluice-app`. Expected: FAIL.
- [ ] **Step 3:** Implement. Keep the task handle in managed state (`Mutex<Option<JoinHandle<()>>>`).
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(app): bridge the connection stream to the webview`.

### Task 9: Connections screen

**Files:**
- Create: `app/src/connections.ts` (pure), `app/src/connections.test.ts`, `app/src/views/Connections.tsx`
- Modify: `app/src/types.ts` (add `Connection`, `ConnectionsFrame`, `ConnState`, `ConnectionCounts`, and `Snapshot.connections`, mirroring the Rust JSON), `app/src/store.ts` (`View` gains `"connections"`), `app/src/Shell.tsx` (nav item, title "Connections"), `app/src/icons.tsx` (`ConnectionsIcon`: two nodes joined by a link, same 24px / 2px round-stroke style), `app/src/App.tsx` (start the stream on entering the view, stop on leaving; request icons for unseen apps from frames), `app/src/demo.ts` (demo frames), `app/src/styles.css`, `app/src/styles.test.ts`

**Interfaces — Produces** (`connections.ts`):
```ts
export type SortKey = "app" | "host" | "port" | "proto" | "state" | "down" | "up" | "open";
export function sortConnections(rows: Connection[], key: SortKey, dir: "asc" | "desc"): Connection[];
export function filterConnections(rows: Connection[], q: { text: string; tcp: boolean; udp: boolean; internet: boolean; local: boolean }): Connection[];
export function groupByApp(rows: Connection[]): { app: string; name: string; count: number; down: number; up: number; rows: Connection[] }[];
export function formatAge(ms: number): string;   // "12s", "3m", "1h 4m", "2d 3h"
export function stateLabel(s: ConnState): string; // "Established", "Listening", "Open", "Closing", ...
```

- [ ] **Step 1: Write failing tests** in `connections.test.ts`:
  - `sort_by_down_desc_default`.
  - `sort_by_host_uses_name_then_ip`.
  - `filter_text_matches_app_host_or_ip`: `"steam"`, `"googleapis"` and `"192.0.2"` each match. Case-insensitive.
  - `filter_chips`: TCP off hides TCP rows. Internet and Local both off hides every row with a scope but keeps listeners.
  - `group_sums_counts_and_rates`.
  - `format_age_vectors`: 0 → "0s", 59_000 → "59s", 61_000 → "1m", 3_840_000 → "1h 4m", 183_600_000 → "2d 3h".
- [ ] **Step 2: Write failing CSS contract tests** in `styles.test.ts`:
  - `connections_host_ellipsis`: `.conn__host` has `overflow: hidden`, `text-overflow: ellipsis` and `white-space: nowrap`.
  - `connections_closed_dim`: `.conn--closed` lowers emphasis with `opacity` or an `on-surface-variant` colour.
  - The Connections table uses `table-layout: fixed` and `col.col-num` for Down, Up and Open.
- [ ] **Step 3:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 4: Implement the screen** to the spec's layout.
  - **Columns:** App (avatar or icon and name), Remote host (name on top, IP under it in mono; listeners show "— (listening)"), Port, Proto, State, ↓, ↑, Open.
  - **Sorting:** clickable column headers with `aria-sort`.
  - **Controls:** chips for TCP · UDP and Internet · Local network (`aria-pressed`), and a "Group by app" switch.
  - **Footer:** "N more not shown" when `omitted > 0`.
  - **Empty and disconnected states:** worded like the Apps screen.
  - **Demo mode:** about 25 plausible rows (some listening, some closed, mixed scopes).
  - The drawer gets a Connections item after Apps. The collapsed rail shows its icon with a `title`.
- [ ] **Step 5:** Run the gate. Take screenshots into the scratchpad:
  - `conn-wide.png` (1440×900, dark);
  - `conn-grouped.png`;
  - `conn-800.png`;
  - `conn-light.png`.

  Check that the number columns hold still for 10 s, that no value is clipped, and that a 253-char host ellipsizes.
- [ ] **Step 6:** Commit `feat(app): Connections screen`.

### Task 10: Dashboard card and docs

**Files:**
- Modify: `app/src/views/Live.tsx`, `app/src/styles.css`, `app/src/styles.test.ts`, `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`

- [ ] **Step 1: Write a failing test** `active_connections_card`: `Live.tsx` no longer renders "Apps online" and renders "Active connections". The card is a `button`, or has `role="link"` and `tabindex="0"`.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement the card.**
  - Value: `snap.connections.total`. Subline: "N apps" (singular "1 app").
  - Clicking it, or Enter/Space, opens the Connections view.
  - The demo snapshot fills the counts.
- [ ] **Step 4: Update the v1 spec.**
  - §8.0: the chart's upload line is solid, not dashed.
  - The Active connections card is live; countries still need GeoIP.
  - §8.1 Connections: names from Windows DNS events, no reverse DNS (user decision).
  - §11 roadmap: phase 2 is done once this merges; IPC is protocol 3.
- [ ] **Step 5:** Run the gate. Take a screenshot `conn-dashboard.png`.
- [ ] **Step 6:** Commit `feat(app): Active connections card; docs for Connections`.
