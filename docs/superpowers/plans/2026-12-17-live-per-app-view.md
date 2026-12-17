# Live Per-App View Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show live per-app upload and download speeds, captured with ETW in `sluiced` and served over a named pipe, in `sluice top` and the Tauri app's live table.

**Architecture:**
- **Capture:** the ETW `Microsoft-Windows-Kernel-Network` provider (via `ferrisetw`) adds per-PID byte counts to a shared accumulator. The daemon's 1 Hz loop drains it, resolves each PID to an app (an executable path), and rates per app with the existing `RateEngine<AppId>`.
- **Distribution:** snapshots go through a `tokio::sync::watch` channel to named-pipe clients (`interprocess`, SDDL-secured).
- **Clients:** the CLI and the Tauri backend share one client module in `sluice-ipc`. The Tauri backend forwards snapshots to the webview as events.

**Tech Stack:**
- Rust 1.89+: tokio, ferrisetw 1.2, interprocess 2.4 (tokio feature), windows-sys 0.61, png 0.18, base64.
- Tauri 2, SolidJS + TypeScript.
- Front-end tests use Node's built-in test runner (`node --test`, with native type stripping).

**Spec:** `docs/superpowers/specs/2026-12-17-live-per-app-view-design.md`

## Global Constraints

- **Downloads:** no network downloads during the day except small ones. All crates named here are in the local cargo cache. Every cargo command uses `--offline`.
  - If `--offline` fails because a crate is missing, stop and report it. Do not fetch.
  - npm: no new packages.
- **`unsafe`:** only in thin, commented FFI wrappers.
  - `sluice-capture-win`: process lookup
  - `app/src-tauri`: icons
  - `sluice-cli`: console
  - `sluiced` itself has none.
  - GUI and CLI must not depend on `sluice-capture-win`.
- **Pipe:** `\\.\pipe\sluice`. SDDL `D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)`, `accept_remote = false`. No TCP ports.
- **Server limits:** `MAX_FRAME` (1 MiB, existing), at most 16 concurrent clients, `Hello` required within 10 s.
- **Activity window:** an app is in a snapshot only if it had traffic in the last 10 s. Totals live for the daemon's lifetime.
- **Loopback:** traffic to or from `127.0.0.0/8` or `::1` is dropped. LAN traffic is kept.
- **Retries:** clients retry every 2 s when the daemon is down. The GUI keeps 60 samples per app.
- **Copy (exact):**
  - Not running: "Sluice service is not running (start sluiced as administrator)"
  - Version mismatch: "Sluice service is version X, this client is version Y; update both"
- **Commits:**
  - Conventional Commits, staged by path. Never stage `Claude outputs/`.
  - No `Co-authored-by` trailer.
  - Never push to `main`. Claude never merges PRs.
- Both clients run unelevated. Only `sluiced` needs admin.

## Review Focus

1. **A process exits or denies access before lookup:** the row shows under "Unknown", with no panic and no spam in the log. A cached name is reused when a known PID exits mid-second. (Task 3)
2. **The daemon restarts while clients are connected:** the CLI and GUI switch to "not running" and recover by themselves within about 2 s. (Tasks 7, 8, 10)
3. **A hostile or broken client** (garbage bytes, oversize length, silence, 17th connection): that client is dropped and the daemon and other clients are unaffected. (Tasks 5, 6)
4. **A stale `Sluice` ETW session after a crash or kill:** the next start succeeds. (Task 2)
5. **Non-ASCII install paths** (for example `C:\Users\Nimal Perera\AppData\...\Diskörd.exe`): resolved, grouped and displayed correctly. (Task 3)

---

## PR 1: capture, daemon, IPC, `sluice top` (branch `feat/live-per-app-view`, already holds the spec)

### Task 1: ETW event mapping, loopback filter, accumulator

**Files:**
- Create: `crates/sluice-capture-win/src/events.rs`
- Create: `crates/sluice-capture-win/src/accumulator.rs`
- Modify: `crates/sluice-capture-win/src/lib.rs` (add the `mod`s)

**Interfaces:**
- Produces:
  - `events::map_event_id(id: u16) -> Option<(Direction, Protocol)>`
  - `events::is_loopback(addr: &std::net::IpAddr) -> bool`
  - `accumulator::Accumulator` (`Default`, `Send + Sync`) with:
    - `fn add(&self, pid: Pid, direction: Direction, protocol: Protocol, bytes: u64)`
    - `fn drain_into(&self, out: &mut Vec<ByteDelta>)`

- [ ] **Step 1: Write failing tests** (in each file's `#[cfg(test)] mod tests`)

```rust
#[test] fn maps_all_eight_kernel_network_ids() {
    use Direction::*; use Protocol::*;
    for (id, want) in [(10, (Up, Tcp)), (11, (Down, Tcp)), (26, (Up, Tcp)), (27, (Down, Tcp)),
                       (42, (Up, Udp)), (43, (Down, Udp)), (58, (Up, Udp)), (59, (Down, Udp))] {
        assert_eq!(map_event_id(id), Some(want), "id {id}");
    }
    assert_eq!(map_event_id(12), None); // TCP connect: not a byte event
}
#[test] fn loopback_v4_v6() {
    assert!(is_loopback(&"127.0.0.1".parse().unwrap()));
    assert!(is_loopback(&"127.8.9.10".parse().unwrap()));
    assert!(is_loopback(&"::1".parse().unwrap()));
    assert!(!is_loopback(&"192.168.1.10".parse().unwrap()));
    assert!(!is_loopback(&"::ffff:8.8.8.8".parse().unwrap()));
}
#[test] fn drain_sums_per_key_and_empties() {
    let acc = Accumulator::default();
    acc.add(7, Direction::Up, Protocol::Udp, 100);
    acc.add(7, Direction::Up, Protocol::Udp, 50);
    acc.add(7, Direction::Down, Protocol::Tcp, 10);
    let mut out = Vec::new();
    acc.drain_into(&mut out);
    out.sort_by_key(|d| (d.bytes));
    assert_eq!(out.len(), 2);
    assert_eq!(out[1], ByteDelta { pid: 7, direction: Direction::Up, protocol: Protocol::Udp, bytes: 150 });
    out.clear(); acc.drain_into(&mut out);
    assert!(out.is_empty());
}
#[test] fn add_saturates() { /* add u64::MAX then 1 → drained bytes == u64::MAX */ }
```

- [ ] **Step 2:** Run `cargo test -p sluice-capture-win --offline`. Expected: compile FAIL (items not defined).
- [ ] **Step 3: Implement.**
  - `Accumulator` wraps `Mutex<HashMap<(Pid, Direction, Protocol), u64>>`. `drain_into` uses `map.drain()` under the lock, so capacity is kept and the callback does not allocate in steady state.
  - `is_loopback` also treats IPv4-mapped IPv6 loopback (`::ffff:127.x`) as loopback.
- [ ] **Step 4:** `cargo test -p sluice-capture-win --offline`. Expected: PASS.
- [ ] **Step 5:** `cargo clippy -p sluice-capture-win --all-targets --offline -- -D warnings` is clean. Then commit `feat(capture): map Kernel-Network events and accumulate bytes per process`.

### Task 2: `EtwCapture` with a real ETW session, plus a CI smoke test

**Files:**
- Modify: `Cargo.toml`: workspace dependency `ferrisetw = "1.2"`.
- Modify: `crates/sluice-capture-win/Cargo.toml`: Windows deps `ferrisetw`, `tracing`, `sluice-core`.
- Modify: `crates/sluice-capture-win/src/lib.rs`
- Create: `crates/sluice-capture-win/tests/etw_smoke.rs`
- Modify: `.github/workflows/ci.yml`: Windows job, a step after "Test".

**Interfaces:**
- Consumes: Task 1 items.
- Produces:
  - `EtwCapture::new() -> sluice_core::Result<EtwCapture>` (session name `"Sluice"`)
  - `EtwCapture::with_session_name(name: &str) -> Result<EtwCapture>`
  - `impl Capture for EtwCapture` (drain = `Accumulator::drain_into`)
  - `impl Drop` stops the session.

- [ ] **Step 1: Write the ignored smoke test** `tests/etw_smoke.rs`

```rust
#[test]
#[ignore = "needs administrator rights; CI runs it with --ignored"]
fn sees_udp_send_of_this_process() {
    let name = format!("Sluice-test-{}", std::process::id());
    let mut cap = sluice_capture_win::EtwCapture::with_session_name(&name).expect("start ETW (admin?)");
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    let me = std::process::id();
    let mut seen = 0u64;
    let mut out = Vec::new();
    for _ in 0..30 {                      // up to ~3 s: ETW real-time buffers flush about once per second
        sock.send_to(&[0u8; 512], "192.0.2.1:9").unwrap(); // TEST-NET-1: routed out, never answered
        std::thread::sleep(std::time::Duration::from_millis(100));
        out.clear(); cap.drain(&mut out).unwrap();
        seen += out.iter().filter(|d| d.pid == me && d.direction == Direction::Up && d.protocol == Protocol::Udp)
                         .map(|d| d.bytes).sum::<u64>();
        if seen >= 512 { break; }
    }
    assert!(seen >= 512, "expected at least 512 B of UDP send from pid {me}, saw {seen}");
    drop(cap);
    // A stale-session restart must work: start the same name twice in a row.
    let _again = sluice_capture_win::EtwCapture::with_session_name(&name).expect("restart after stop");
}
```

- [ ] **Step 2:** Run `cargo test -p sluice-capture-win --offline -- --ignored` from the non-elevated shell. Expected: FAIL, with the access-denied error from Step 3's message. That proves the error path; the pass path runs in CI.
- [ ] **Step 3: Implement.**
  - Provider: `Provider::by_guid(GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88)).any(0x30)` (the IPv4 and IPv6 keywords), with a callback.
  - The callback:
    1. Skips the event unless `map_event_id(record.event_id())` is `Some`.
    2. Gets the schema via `SchemaLocator`, then parses `PID: u32`, `size: u32`, `saddr: IpAddr` and `daddr: IpAddr` (ferrisetw implements `TryParse<IpAddr>`).
    3. Skips the event if either address is loopback; otherwise calls `acc.add`.
    4. Never panics. Parse errors are counted in an `AtomicU64` and logged once per minute at most from `drain`.
  - Before `UserTrace::new().named(name).enable(provider).start_and_process()`, call `ferrisetw::trace::stop_trace_by_name(name)` and ignore its error. That clears a stale session.
  - If start fails, return `Error::Backend(format!("could not start the ETW session ({e:?}); sluiced must run as administrator"))`.
  - `Drop` calls `UserTrace::stop`. The trace is held in an `Option` and taken in `drop`.
- [ ] **Step 4: Add the CI step.** In the Windows job, add this after `Test` (GitHub's Windows runner is elevated):

```yaml
      - name: ETW smoke test (runner is elevated)
        run: cargo test -p sluice-capture-win --locked -- --ignored
```

- [ ] **Step 5:** `cargo build --workspace --offline` succeeds and updates `Cargo.lock` from the cache. Then `cargo clippy --workspace --all-targets --offline -- -D warnings`. Commit `feat(capture): ETW Kernel-Network session for per-process bytes`, including `Cargo.lock`.

### Task 3: PID → app resolution

**Files:**
- Modify: `crates/sluice-core/src/types.rs`: `AppInfo`.
- Modify: `crates/sluice-core/src/traits.rs`: `AppResolver`. Re-export both in `lib.rs`.
- Modify: `Cargo.toml`: workspace dependency `windows-sys = "0.61"`.
- Modify: `crates/sluice-capture-win/Cargo.toml`: features `Win32_Foundation`, `Win32_System_Threading`.
- Create: `crates/sluice-capture-win/src/process.rs`
- Create: `crates/sluice-capture-linux/src/process.rs` (and its `mod`)

**Interfaces:**
- Produces, in `sluice_core`:
  - `pub struct AppInfo { pub app: AppId, pub name: String }` (`Clone, Debug, PartialEq, Eq`), with:
    - `AppInfo::system()`: `AppId("system")`, name `"System"`
    - `AppInfo::unknown()`: `AppId("unknown")`, name `"Unknown"`
  - `pub trait AppResolver: Send { fn resolve(&mut self, pid: Pid) -> AppInfo; }`
- Produces, in `sluice_capture_win::process`:
  - `pub fn normalise_path(raw: &str) -> String`: lowercase; `/` → `\`; strip a `\\?\` prefix.
  - `pub fn display_name(raw: &str) -> String`: the file stem with its original case; for an empty stem, the whole input.
  - `pub struct WinAppResolver` (`Default`), which implements `AppResolver`.
- Produces, in `sluice_capture_linux::process`:
  - `pub struct ProcAppResolver` (`Default`). It reads `/proc/<pid>/exe`; PID 0 → `system()`; on failure → `unknown()`.

- [ ] **Step 1: Write failing tests** (in `process.rs`)

```rust
#[test] fn normalises() {
    assert_eq!(normalise_path(r"C:\Program Files\Steam\Steam.EXE"), r"c:\program files\steam\steam.exe");
    assert_eq!(normalise_path(r"\\?\C:/Games/X.exe"), r"c:\games\x.exe");
}
#[test] fn non_ascii_paths_survive() {
    let raw = r"C:\Users\Nimal Perera\AppData\Local\Diskörd\Diskörd.exe";
    assert_eq!(display_name(raw), "Diskörd");
    assert_eq!(normalise_path(raw), r"c:\users\nimal perera\appdata\local\diskörd\diskörd.exe");
}
#[test] fn system_pids() { let mut r = WinAppResolver::default();
    assert_eq!(r.resolve(0), AppInfo::system()); assert_eq!(r.resolve(4), AppInfo::system()); }
#[test] fn resolves_own_process() { let mut r = WinAppResolver::default();
    let info = r.resolve(std::process::id());
    assert!(info.app.0.ends_with(".exe")); assert_eq!(info.app.0, info.app.0.to_lowercase()); }
#[test] fn dead_pid_is_unknown() { let mut r = WinAppResolver::default();
    assert_eq!(r.resolve(0xFFFF_FFF0), AppInfo::unknown()); }
#[test] fn exited_known_pid_keeps_cached_name() {
    let mut child = std::process::Command::new("cmd").args(["/C", "exit"]).spawn().unwrap();
    let pid = child.id(); let mut r = WinAppResolver::default();
    let first = r.resolve(pid);           // may already be unknown if it exited very fast; skip if so
    child.wait().unwrap();
    if first != AppInfo::unknown() { assert_eq!(r.resolve(pid), first); }
}
```

- [ ] **Step 2:** `cargo test -p sluice-capture-win --offline`. Expected: compile FAIL.
- [ ] **Step 3: Implement `WinAppResolver`.**
  - It holds a cache `HashMap<Pid, (u64 /* creation FILETIME */, AppInfo)>`.
  - `resolve(pid)`:
    1. PIDs 0 and 4 → `system()`.
    2. `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, then `GetProcessTimes` for the creation time.
       - If the cache has the same creation time → return the cached entry.
       - Otherwise `QueryFullProcessImageNameW` with a 32 KiB UTF-16 buffer, then `String::from_utf16_lossy`. Store and return `AppInfo { app: AppId(normalise_path(..)), name: display_name(..) }`.
    3. If `OpenProcess` fails and the cache has the PID, return the cached entry (the process exited this second). Otherwise → `unknown()`.
  - Close the handle on every path (a small RAII wrapper).
  - Evict cache entries not resolved for 5 minutes. Check this at most once a minute.
  - Every `unsafe` block gets a `// SAFETY:` comment.
- [ ] **Step 4:** `cargo test -p sluice-capture-win -p sluice-core --offline`. Expected: PASS. Then `cargo clippy --workspace --all-targets --offline -- -D warnings`.
- [ ] **Step 5:** Commit `feat(capture): resolve processes to apps by executable path`.

### Task 4: per-app aggregation in the daemon

**Files:**
- Create: `crates/sluice-daemon/src/apps.rs`
- Modify: `crates/sluice-ipc/src/lib.rs`: rename `AppStat.today` to `total` (doc: bytes since `sluiced` started).
- Modify: `app/src/types.ts`, `app/src/demo.ts`, `app/src/App.tsx`: same rename (`today` → `total`). Keep the UI as is otherwise.

**Interfaces:**
- Consumes: `AppInfo`, `RateEngine<AppId>`, `sluice_ipc::{Snapshot, AppStat}`.
- Produces:
  - `pub const ACTIVE_WINDOW: Duration = Duration::from_secs(10);`
  - `pub struct AppTable`, `Default`, with:
    - `fn record(&mut self, info: &AppInfo, pid: Pid, direction: Direction, bytes: u64, now: Instant)`
    - `fn tick(&mut self, elapsed: Duration, now: Instant, unix_ms: u64) -> Snapshot`: active apps only, sorted by `up_bps + down_bps` descending, then by name. `pids` are sorted, deduplicated, and seen within the active window. They are cleared when the app drops out.

- [ ] **Step 1: Write failing tests** (in `apps.rs`; the time base is `let t0 = Instant::now();`, and later instants are `t0 + Duration`)
  - `groups_pids_of_one_app`: two PIDs with the same `AppInfo` → one `AppStat` with `pids == [1, 2]` and the summed rate.
  - `sorts_by_total_rate_desc`: three apps with different bytes → the order is checked.
  - `drops_after_active_window`: record at `t0`, then tick at `t0+1s` (present) and at `t0+11s` (absent).
  - `total_survives_dropout`: 100 B at `t0`, a tick at `t0+11s` (absent), 50 B at `t0+12s`. The tick has `total.up == 150`.
  - `zero_rate_still_listed_within_window`: record at `t0`, then ticks at `t0+1s` and `t0+2s`. The second tick lists the app with rate 0.
- [ ] **Step 2:** `cargo test -p sluice-daemon --offline`. Expected: FAIL.
- [ ] **Step 3: Implement.** `AppTable` holds `RateEngine<AppId>` and `HashMap<AppId, Entry { name, pids: BTreeSet<Pid>, last_active: Instant }>`. Then make the TS rename, so that `pnpm --filter sluice-app build` passes (no network).
- [ ] **Step 4:** Run `cargo test --workspace --offline` and `pnpm --filter sluice-app build`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): aggregate per-process rates into apps`.

### Task 5: client-handling logic (protocol)

**Files:**
- Modify: `crates/sluice-ipc/src/lib.rs`: add `Response::VersionMismatch { protocol: u32, daemon_version: String }`.
- Modify: `crates/sluice-daemon/Cargo.toml`: dev-dependency `tokio` with `test-util`.
- Create: `crates/sluice-daemon/src/server.rs`

**Interfaces:**
- Produces:
  - `pub const HELLO_TIMEOUT: Duration = Duration::from_secs(10);`
  - `pub async fn serve_client<S: AsyncRead + AsyncWrite + Unpin>(stream: S, snapshots: watch::Receiver<Snapshot>) -> anyhow::Result<()>`
- Protocol:
  1. The first frame must be `Hello` within `HELLO_TIMEOUT`, otherwise close.
  2. On a protocol mismatch, reply `VersionMismatch` and close. On a match, reply `Hello { protocol, daemon_version }`.
  3. `Snapshot` replies with the current `*snapshots.borrow()`.
  4. `Subscribe` sends the current snapshot, then one per `changed()`, until a write fails.
  5. `SetLimit` and `RemoveLimit` reply `Error { message: "not supported yet" }`.
  6. Any frame error (oversize, bad JSON, EOF) → return, which closes the connection.

- [ ] **Step 1: Write failing tests** with `tokio::io::duplex(64 * 1024)`, the client half driven by `write_frame` and `read_frame`
  - `hello_then_snapshot`
  - `protocol_mismatch_gets_version_mismatch_and_close`: a `Hello{protocol: 99}` gets `VersionMismatch{protocol: 1, ..}`, then the next read is EOF.
  - `subscribe_streams_each_change`: send two `watch` updates and read three snapshots (the current one plus two), in order.
  - `silent_client_dropped_after_hello_timeout` (`#[tokio::test(start_paused = true)]`): advance 11 s; `serve_client` returns.
  - `oversize_frame_closes`: write a length prefix of `MAX_FRAME + 1`; `serve_client` returns `Ok` or `Err` and does not hang.
  - `garbage_json_closes`
  - `set_limit_not_supported`
- [ ] **Step 2:** `cargo test -p sluice-daemon --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement `serve_client`, using `tokio::select!` in subscribe mode so that a client EOF ends the loop.
- [ ] **Step 4:** `cargo test -p sluice-daemon -p sluice-ipc --offline`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): serve snapshots to IPC clients`.

### Task 6: transport, and wiring the daemon together

**Files:**
- Modify: `Cargo.toml`: workspace dependency `interprocess = { version = "2.4", features = ["tokio"] }`.
- Modify: `crates/sluice-ipc/Cargo.toml`: `interprocess` as a Windows-only dependency.
- Create: `crates/sluice-ipc/src/transport.rs`
- Modify: `crates/sluice-daemon/src/main.rs`, `crates/sluice-daemon/src/server.rs`

**Interfaces:**
- Produces, in `sluice_ipc::transport`:
  - `pub type Connection`: on Windows, the interprocess tokio `DuplexPipeStream<pipe_mode::Bytes>`; on Unix, `tokio::net::UnixStream`.
  - `pub struct Listener` with:
    - `fn bind() -> io::Result<Self>`: default endpoint `PIPE_NAME` or `SOCKET_PATH`.
    - `fn bind_at(endpoint: &str) -> io::Result<Self>`
    - `async fn accept(&self) -> io::Result<Connection>`
  - `pub async fn connect() -> io::Result<Connection>`
  - `pub async fn connect_at(endpoint: &str) -> io::Result<Connection>`
  - On Windows, `bind_at` uses the SDDL from Global Constraints via `SecurityDescriptor::deserialize` and `accept_remote = false`. On Unix it removes a stale socket file and creates the parent directory.
- Produces, in `server.rs`:
  - `pub const MAX_CLIENTS: usize = 16;`
  - `pub async fn run(listener: Listener, snapshots: watch::Receiver<Snapshot>)`: an accept loop. A `Semaphore` caps clients. When it is full, write `Error { message: "too many clients" }` and drop the connection. Each client runs in a spawned task, and its errors are logged at `debug`.
- Daemon `main`:
  - Use `#[tokio::main(flavor = "current_thread")]` (footprint).
  - Build capture and resolver per OS: `EtwCapture` + `WinAppResolver`, or the Linux stub + `ProcAppResolver`.
  - If the capture fails to start, print the error, which names the admin requirement, and exit with code 1.
  - Each tick: drain → resolve each distinct PID once → `AppTable::record` → `AppTable::tick` → `watch::Sender::send_replace`.
  - Spawn `run`. Ctrl+C drops the capture, which stops the ETW session.

- [ ] **Step 1: Write failing tests**
  - `crates/sluice-ipc/tests/transport.rs` `roundtrip_over_real_endpoint`: bind at a unique endpoint (`\\.\pipe\sluice-test-<pid>-<n>`, or a temp-dir socket on Unix), connect, then `write_frame`/`read_frame` a `Request::Snapshot` each way.
  - In the daemon, `seventeenth_client_rejected`: `run` on a unique endpoint holds 16 connected clients; the 17th reads `Error { message: "too many clients" }`.
- [ ] **Step 2:** `cargo test -p sluice-ipc -p sluice-daemon --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement the transport, `run`, and the `main` wiring.
- [ ] **Step 4:** Run `cargo test --workspace --offline` and `cargo clippy --workspace --all-targets --offline -- -D warnings`. Expected: PASS. The Linux CI job still compiles `sluice-ipc` and `sluice-daemon` (Unix transport path).
- [ ] **Step 5:** Commit `feat(daemon): named-pipe IPC server with a restricted DACL`.

### Task 7: shared client

**Files:**
- Create: `crates/sluice-ipc/src/client.rs`

**Interfaces:**
- Produces:
  - `pub enum ClientError`, `thiserror`, with variants:
    - `NotRunning`
    - `VersionMismatch { daemon_version: String, daemon_protocol: u32 }`
    - `Rejected(String)`
    - `Disconnected`
    - `Frame(crate::Error)`
  - `pub struct Subscription<S>`
  - `pub async fn subscribe() -> Result<Subscription<Connection>, ClientError>`
  - `pub async fn subscribe_at(endpoint: &str) -> Result<Subscription<Connection>, ClientError>`
  - `pub async fn subscribe_over<S: AsyncRead + AsyncWrite + Unpin>(stream: S) -> Result<Subscription<S>, ClientError>`
  - `impl<S> Subscription<S> { pub async fn next(&mut self) -> Result<Snapshot, ClientError> }`
  - `pub fn client_version() -> &'static str` (the crate version)
- Error mapping:
  - A connect error of `NotFound`, `ConnectionRefused` or the Windows pipe-busy timeout → `NotRunning`.
  - EOF while reading → `Disconnected`.
  - `Response::Error` → `Rejected`.

- [ ] **Step 1: Write failing tests** (a fake server over `duplex`)
  - `hello_and_subscribe_then_next`
  - `version_mismatch_maps`
  - `server_eof_is_disconnected`
  - `rejected_maps`
  - `connect_to_missing_endpoint_is_not_running`: uses `subscribe_at` with a random name.
- [ ] **Step 2:** `cargo test -p sluice-ipc --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p sluice-ipc --offline`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ipc): shared subscribe client`.

### Task 8: `sluice top`

**Files:**
- Create: `crates/sluice-cli/src/top.rs`
- Create: `crates/sluice-cli/src/console.rs`
- Modify: `crates/sluice-cli/src/main.rs`
- Modify: `crates/sluice-cli/Cargo.toml`:
  - `tokio`
  - Windows-only `windows-sys`, features `Win32_Foundation`, `Win32_System_Console`

**Interfaces:**
- Produces:
  - `top::format_bytes(bytes: u64) -> String`: same rule as `app/src/format.ts`. Base 1000; units B, KB, MB, GB, TB; no decimals for B or values of 100 and above, otherwise one decimal.
  - `top::render(snapshot: &Snapshot, width: usize, color: bool) -> String`:
    - Header line with the app count and total ↓/↑.
    - Columns: App, Down, Up, Total.
    - Names are truncated with `…` to fit `width` (minimum 40).
    - Colour: down blue, up orange (ANSI 256: 75 and 214).
  - `console::enable_vt() -> bool` and `console::width() -> Option<usize>`. Unix: `true` and `$COLUMNS`.
- `Top { json: bool }` behaviour:
  - **Interactive:** clear the screen (`\x1b[H\x1b[2J`) and render each snapshot.
    - On `NotRunning` or `Disconnected`, print the not-running copy and retry every 2 s.
    - On `VersionMismatch`, print the mismatch copy and exit 1.
  - **`--json`:** print one `serde_json` line per snapshot. On any `ClientError`, print the copy to stderr and exit 1.

- [ ] **Step 1: Write failing tests**
  - `format_bytes_matches_ts`: `0 → "0 B"`, `999 → "999 B"`, `1000 → "1.0 KB"`, `123_456 → "123 KB"`, `12_400_000 → "12.4 MB"`.
  - `render_golden`: two apps, width 60, no colour, compared with an exact multi-line string.
  - `render_truncates_long_names`
  - `render_empty_snapshot`: shows "no network activity".
- [ ] **Step 2:** `cargo test -p sluice-cli --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement. `main` becomes `#[tokio::main(flavor = "current_thread")]`. `std::process::exit(1)` happens only after the message is flushed.
- [ ] **Step 4:** Run `cargo test --workspace --offline` and clippy. Then run `cargo run -p sluice-cli --offline -- top --json` with no daemon running. It must print the not-running copy and exit 1 (`echo $?` → 1).
- [ ] **Step 5:** Commit `feat(cli): live sluice top view`.

### Task 9: hand-off checks and PR 1

- [ ] **Step 1:** Run the full local gate: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --offline -- -D warnings`, `cargo test --workspace --offline`, `pnpm --filter sluice-app build`.
- [ ] **Step 2:** Push `feat/live-per-app-view` and open PR 1: `feat: live per-app capture, IPC server and sluice top`.
  - The body includes a **"Manual checks (pending, user)"** section with the commands below.
  - The body states the PR must not be merged until the numbers are filled in.
  - Watch CI. The ETW smoke test must pass on the elevated runner.

```powershell
cargo build --release -p sluice-daemon -p sluice-cli --offline
# Admin PowerShell:
.\target\release\sluiced.exe
# Normal terminal:
.\target\release\sluice.exe top
# RAM (MB) after ~2 min idle with normal apps open:
(Get-Process sluiced).WorkingSet64/1MB; (Get-Process sluiced).PrivateMemorySize64/1MB
# Idle CPU % (30 s average, normalised to all cores):
(Get-Counter '\Process(sluiced)\% Processor Time' -SampleInterval 1 -MaxSamples 30).CounterSamples.CookedValue | Measure-Object -Average | % { $_.Average / $env:NUMBER_OF_PROCESSORS }
# Then run a speed test (e.g. fast.com) and compare sluice top's browser row with Task Manager's Network column (within ~10%), and note CPU during it.
```

- [ ] **Step 3:** Report the PR link to the user and ask them to run the checks above.

---

## PR 2: app live table (branch `feat/app-live-table` from `feat/live-per-app-view`, PR base `feat/live-per-app-view`)

After PR 1 is squash-merged, run `git rebase --onto origin/main feat/live-per-app-view feat/app-live-table`, force-push with `--force-with-lease`, and set the PR base to `main`.

### Task 10: Tauri backend subscription

**Files:**
- Create: `app/src-tauri/src/daemon.rs`
- Modify: `app/src-tauri/src/main.rs`
- Modify: `app/src-tauri/Cargo.toml`: add `sluice-ipc`, `tokio`.

**Interfaces:**
- Consumes: `sluice_ipc::client::{subscribe, ClientError, client_version}`, `Snapshot`.
- Produces:
  - `#[derive(Serialize, Clone, Debug, PartialEq)] #[serde(tag = "state", rename_all = "snake_case")] pub enum DaemonStatus`, with variants:
    - `Connected`
    - `NotRunning`
    - `VersionMismatch { daemon_version: String, client_version: String }`
  - `pub fn status_for(err: &ClientError) -> DaemonStatus`: `VersionMismatch` maps to itself; everything else → `NotRunning`.
  - `pub fn spawn(app: tauri::AppHandle)`: a loop that runs `subscribe()`, then:
    - emits `"daemon-status"` (only when the status changes) and `"snapshot"` for each `next()`;
    - after an error, sleeps 2 s and starts over.
  - The latest status is kept in managed state, `Mutex<DaemonStatus>`, initially `NotRunning`.
  - `#[tauri::command] fn daemon_status(state) -> DaemonStatus`, so a window that mounts late gets the current state.

- [ ] **Step 1: Write failing tests:** `status_for_maps_each_error` (all six variants, including `Untrusted` → `NotRunning`, per ruling R16) and `status_serialises_with_state_tag`. The JSON is `{"state":"version_mismatch","daemon_version":"0.2.0","client_version":"0.1.0"}`.
- [ ] **Step 2:** `cargo test -p sluice-app --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement. Use `tauri::async_runtime::spawn` in `.setup()` and register the command.
- [ ] **Step 4:** Run `cargo test -p sluice-app --offline` and `cargo clippy -p sluice-app --all-targets --offline -- -D warnings`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(app): subscribe to sluiced and forward snapshots`.

### Task 11: app icons

**Files:**
- Create: `app/src-tauri/src/icons.rs`
- Modify: `app/src-tauri/Cargo.toml`:
  - `png = "0.18"`, `base64` (the version in `Cargo.lock`, offline)
  - Windows-only `windows-sys` features: `Win32_Foundation`, `Win32_UI_Shell`, `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_Storage_FileSystem`

**Interfaces:**
- Produces:
  - `pub fn is_allowed_path(path: &str) -> bool`: an absolute drive path (`X:\`) ending in `.exe` (case-insensitive). Everything else is refused, including `system`, `unknown`, UNC paths and relative paths.
  - `pub fn encode_png_data_url(width: u32, height: u32, bgra: &[u8]) -> Result<String, String>`: BGRA → RGBA. If every alpha byte is 0, set alpha to 255. PNG-encode it and return `data:image/png;base64,...`.
  - `pub const SUPPORT_URL: &str = "https://buymeacoffee.com/nureka.rodrigo";`
  - `#[tauri::command] pub fn open_support_page() -> Result<(), String>`:
    - Opens `SUPPORT_URL` in the default browser via `ShellExecuteW` with `"open"`.
    - The webview never passes a URL, so it cannot open arbitrary links.
    - It lives in `icons.rs` because it shares the `Win32_UI_Shell` FFI; a small `shell.rs` is fine instead.
    - The user asked for this link on 2026-12-17.
  - `#[tauri::command] pub fn app_icon(path: String, cache: State<IconCache>) -> Result<String, String>`: checks `is_allowed_path`, then the cache (`Mutex<HashMap<String, Option<String>>>`), then extracts the icon (Windows: `SHGetFileInfoW` with `SHGFI_ICON | SHGFI_LARGEICON`, `GetIconInfo`, `GetDIBits` at 32 bpp top-down). It frees the icon and bitmaps on every path and caches failures as `None`.

- [ ] **Step 1: Write failing tests**
  - `allowed_paths` (accepts `C:\x\y.EXE`; rejects `system`, `\\server\a.exe`, `a.exe`, `C:\x\y.dll`)
  - `png_roundtrip`: a 2×1 BGRA buffer, decoded with `png::Decoder`, gives the expected RGBA.
  - `opaque_fix_when_alpha_all_zero`
  - Windows only: `extracts_icon_for_own_exe`: `app_icon` logic on `std::env::current_exe()` returns a `data:image/png;base64,` prefix. Call an inner `fn icon_for(path) -> Option<String>` so no Tauri state is needed.
- [ ] **Step 2:** `cargo test -p sluice-app --offline`. Expected: FAIL.
- [ ] **Step 3:** Implement and register the command. Add `// SAFETY:` comments.
- [ ] **Step 4:** Run `cargo test -p sluice-app --offline` and clippy. Expected: PASS.
- [ ] **Step 5:** Commit `feat(app): per-app icons from executables`.

### Task 12: live table front end

**Files:**
- Create: `app/src/history.ts`, `app/src/history.test.ts`
- Modify: `app/src/App.tsx`, `app/src/styles.css`, `app/src/types.ts` (adds `DaemonStatus`)
- Create: `app/src/theme.css` (Material Design 3 tokens), `app/src/icons.tsx` (Sluice's outline icon set as inline SVG), `app/src/assets/fonts/` (self-hosted Roboto Flex and Roboto Mono `woff2`, latin subset, with their `OFL.txt`)
- Modify: `app/tsconfig.json`: `"exclude": ["src/**/*.test.ts"]`
- Modify: `app/package.json`: script `"test": "node --test \"src/**/*.test.ts\""`
- Modify: `.github/workflows/ci.yml`: Windows job step `pnpm --filter sluice-app test` after "Build front end".

**Interfaces:**
- Produces, in `history.ts` (imports only `import type`, so Node's type stripping runs it without a bundler):
  - `export const HISTORY_LEN = 60`
  - `export function pushSnapshot(hist: Map<string, number[]>, snap: Snapshot): Map<string, number[]>`: returns a new map. Each app in the snapshot gets `up_bps + down_bps` appended, keeping the last 60 samples. Apps not in the snapshot are removed.
  - `export function sparklinePoints(samples: number[], width: number, height: number): string`: an SVG `points` string. x is spaced so that the last sample sits at `width`. y is normalised to the max, and all zeros are drawn along `y = height`. An empty array gives `""`.

- [ ] **Step 1: Write failing tests** (`node:test`, `node:assert/strict`)
  - `keeps last 60`: 61 pushes, then length 60 and the first sample is the second pushed.
  - `drops absent apps`
  - `sums up and down`
  - `points for [0, 5, 10] in 20×10`: equals `"0,10 10,5 20,0"`
  - `all zeros flat`
  - `empty gives empty string`
- [ ] **Step 2:** `pnpm --filter sluice-app test`. Expected: FAIL (module missing).
- [ ] **Step 3: Implement `history.ts`, then `App.tsx`.**
  - In Tauri (`"__TAURI_INTERNALS__" in window`):
    - Call `invoke("daemon_status")` on mount.
    - `listen("daemon-status")` and `listen("snapshot")`. The snapshot listener updates the snapshot signal and the history signal through `pushSnapshot`.
  - In a plain browser, keep the demo feed and the "demo data" badge.
  - Banner copy:
    - `not_running`: "Sluice service is not running (start sluiced as administrator)"
    - `version_mismatch`: "Sluice service is version X, this client is version Y; update both"
  - **Visual design: Material Design 3** (v1 design §8.3; user decision 2026-12-17):
    - `theme.css` defines M3 colour roles as `--md-sys-color-*` custom properties for a dark scheme (default) and a light scheme (`@media (prefers-color-scheme: light)`), generated from one seed colour (builder's pick), plus `--sluice-down` (blue) and `--sluice-up` (orange) tuned to ≥ 4.5:1 contrast on `surface` in both schemes. Type scale as `--md-sys-typescale-*` (title-large, title-small, body-medium, label-medium, label-small), shape (`--md-sys-shape-corner-*`), motion (`--md-sys-motion-*`). Components use only these tokens; no hard-coded colours.
    - Fonts: `@font-face` for Roboto Flex (text) and Roboto Mono (numbers, `font-variant-numeric: tabular-nums`) from `app/src/assets/fonts/`; no remote font URLs anywhere.
    - Layout: an M3 small top app bar (title "Sluice", the Sluice logo before the title, the Support link as a text button with a heart icon on the right); the table sits on a `surface-container` card with M3 corner `medium`; header row in `label-medium` / `on-surface-variant`; rows separated by `outline-variant`; hover uses an M3 state layer (8% `on-surface`).
    - Service banner: an M3 banner (`surface-container-high`, `error` icon for not running / version mismatch) above the table.
    - "demo data" badge: an M3 assist chip.
    - Focus: visible `:focus-visible` ring in `primary`. Respect `prefers-reduced-motion`.
    - Icons in `icons.tsx` are Sluice's own outline set from the dashboard design (24 px grid, 2 px round strokes, `currentColor`): `LogoIcon`, `HeartIcon`, `WarningIcon` and `AppsIcon` as the generic app icon, each as a Solid component with `aria-hidden`. *(User decision, 2026-12-17: replaces Material Symbols.)*
  - Columns: icon, App, Download, Upload, Total, last 60 s (an inline `<svg><polyline points=…>` 80×20).
  - A row with `up_bps + down_bps === 0` gets the class `idle`. Idle rows dim by colour, not opacity, so the text keeps WCAG AA contrast: their cells (rates included) use `--md-sys-color-on-surface-variant`, and only the icon and sparkline fade (`opacity: .45`).
  - Sparkline stroke: `primary` (it shows combined speed, so neither traffic colour).
  - Icons: call `invoke("app_icon", { path: a.app })` once per app id, cached in a signal map. If it fails, show a generic inline SVG icon.
  - Unlisten everything in `onCleanup`.
  - Header: a small "Support Sluice" link (M3 text button, `favorite` glyph plus text, `on-surface-variant` until hovered).
    - In Tauri, clicking it calls `invoke("open_support_page")`.
    - In a plain browser it is a normal `<a href={SUPPORT_URL} target="_blank" rel="noopener">`.
- [ ] **Step 4:** Run `pnpm --filter sluice-app test` and `pnpm --filter sluice-app build`. Expected: PASS. `grep -rE "https?://" app/src --include=*.css` finds nothing (no remote assets).
  - Manual: run `pnpm --filter sluice-app tauri dev` with no daemon; the banner shows.
  - The user's hand-off: with `sluiced` running as admin, rows, icons and sparklines are live.
- [ ] **Step 5:** Commit `feat(app): live per-app table with sparklines`.
- [ ] **Step 6:** Push `feat/app-live-table` and open PR 2, `feat(app): live per-app table`, with base `feat/live-per-app-view`. Note in the body that it needs a rebase after PR 1 merges. CI runs on PRs to any base, so it checks PR 2 right away.
