# Live per-app view: design

Date: 2026-12-17. Status: draft for approval. Parent: `2026-12-16-sluice-v1-design.md`.

## Intent

The first real feature: show which apps are using the network right now, and how fast, updated every second. This answers the core user question from the v1 design: "Something is eating my bandwidth while I play. What is it?"

It runs end to end: capture in the privileged daemon (`sluiced`), IPC, a terminal view (`sluice top`) and the GUI live table. Later features (history, limits, connections view) build on this pipeline.

## What the user sees

1. Starts `sluiced` from an **admin** terminal. Installing it as a Windows service is a later feature.
2. Runs `sluice top` in a normal terminal, or opens the Sluice app.
3. Sees one row per **app**: every process of a multi-process app, such as a browser, is grouped into one row. Each row shows:
   - name
   - icon (GUI only)
   - upload speed
   - download speed
   - total since `sluiced` started
4. Rows are sorted by current speed (up + down). An app with no traffic in the last 10 seconds drops off the list. In the GUI, a row whose current speed is zero is drawn dimmed until it drops off.
5. GUI only: each row has a small 60-second speed graph (a sparkline).
6. If `sluiced` is not running, both the app and `sluice top` say "Sluice service is not running". They keep retrying about every 2 seconds and pick it up when it starts. No error dialogs or crashes.

Sketch of the GUI table:

```
 App                    Down        Up       Total       last 60 s
 [ico] Steam            12.4 MB/s   80 KB/s  1.9 GB      ▁▂▅█▇▅
 [ico] Chrome           1.1 MB/s    40 KB/s  220 MB      ▁▁▂▁▃▁
 [ico] Discord          30 KB/s     28 KB/s  12 MB       ▁▁▁▁▁▁
 (dimmed) OneDrive      0 B/s       0 B/s    4 MB
```

`sluice top` shows the same columns without the icon and sparkline, redrawn in place every second. `sluice top --json` prints one snapshot per line instead, for scripts.

## Goals

- Correct per-app upload and download rates for TCP and UDP, IPv4 and IPv6. Games mostly use UDP.
- Footprint, measured and written in the PR description: `sluiced` with about 50 active apps under 30 MB RAM and under 1% CPU at idle. Also measure CPU during a download speed test and record it; no hard target for that yet.
- Both clients run as a normal user; only `sluiced` is elevated.

## Non-goals (later features)

- History and the store (`sluice-store` is not wired in yet).
- Limits and the block toggle (`SetLimit` and `RemoveLimit` reply with an error, "not supported yet").
- Connections view, remote hosts.
- Windows service install and autostart, tray.
- `svchost.exe` split by service name (all `svchost` processes group into one row for now).
- Linux capture (the stubs stay as they are).

## Anti-goals

- Any effect on network latency. Capture only reads ETW events and never touches packets.
- Opening a network port. IPC is a local named pipe only.
- A heavy idle cost, for example polling every process each second.

## Approaches considered

### How the GUI gets live data

| Approach | Trade-off | Verdict |
|---|---|---|
| **The Tauri Rust backend holds one subscription to the daemon pipe and emits each snapshot as an event to the webview** | One connection; reconnect logic in Rust; webview code only listens | **Chosen** |
| The webview calls a Tauri command every second | A new pipe connection each second, reconnect logic in the UI, more work for the same result | Rejected |
| The daemon serves local HTTP or a WebSocket and the webview connects directly | Opens a local port that other programs and web pages can probe; breaks the "local, trustworthy" promise | Rejected |

### How capture gets per-process bytes

| Approach | Trade-off | Verdict |
|---|---|---|
| **ETW `Microsoft-Windows-Kernel-Network` provider via `ferrisetw`** | Per-send and per-receive events with PID and size, TCP and UDP. Needs admin; one event per send or receive | **Chosen** (also the plan in the v1 design) |
| `GetPerTcpConnectionEStats` polling | TCP only: misses UDP, so misses most game traffic | Rejected |
| WinDivert / WFP | Driver, sits in the packet path | Out of scope (v1.x limiting) |

## Design

### Capture (`sluice-capture-win`)

- `EtwCapture::new()` starts a real-time ETW user trace session named `Sluice` with the `Microsoft-Windows-Kernel-Network` provider (GUID `7DD42A49-5329-4832-8DFD-43D979153A88`).
  - If a stale session with that name is left over from a crash, stop it and start again.
  - If it fails without admin rights, it returns a clear error that tells the user to run it as administrator.
- The session's processing thread runs the callback. The callback handles TCP send and receive and UDP send and receive, IPv4 and IPv6 (event ids 10, 11, 26, 27, 42, 43, 58, 59), and reads the `PID`, `size`, `saddr` and `daddr` properties.
  - Use the payload `PID`, not the event header PID.
  - Map the event id to `(Direction, Protocol)` in a pure function with unit tests.
- **Loopback is dropped:** an event is skipped if either address is loopback (`127.0.0.0/8` or `::1`). LAN traffic is kept.
- The callback adds bytes into a shared accumulator (a `Mutex<HashMap<(Pid, Direction, Protocol), u64>>` or similar). `drain()` swaps the accumulator out and turns it into `ByteDelta`s.
  - The callback does no allocation per event in steady state and never blocks for long.
- Dropping `EtwCapture` stops the session, so Ctrl+C does not leave it running.

### App grouping (new module in `sluiced`, Windows parts in `sluice-capture-win`)

- PID → executable path via `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`.
  - Cache per PID. Key the cache on PID and process creation time, so a reused PID is not misnamed.
  - PID 0 and 4 → app "System".
  - A process that exited before lookup or denies access → app "Unknown".
- `AppId` = the normalised path (lower case, `\` separators). Display `name` = the file's description from its version resource if present, else the file stem (for example `chrome`). Use whichever is cheaper to implement first; the version resource can follow.
- The 1 Hz loop already rates per PID. Add a per-app aggregation: sum PID rates and totals into apps, and keep each app's last-active instant.
  - Snapshots include only apps active in the last 10 seconds.
  - Totals are kept for the daemon's lifetime even after an app drops off.

### IPC server (`sluiced` + `sluice-ipc`)

- Named pipe `\\.\pipe\sluice` via tokio's `NamedPipeServer` (its flush is a no-op: a real pipe flush blocks a thread until the client reads, so the server never flushes).
- **Pipe security:** the security descriptor lets authenticated local users read and write, and denies network logons. The default descriptor gives non-admin users read only, which would block normal-user clients.
- Each connection:
  1. The client sends `Hello { protocol }`. If the protocol does not match, the daemon replies `Error` and closes.
  2. `Snapshot` replies once.
  3. `Subscribe` streams a `Snapshot` every tick until the client disconnects.
- Snapshots go through a `tokio::sync::watch` channel from the loop to every connection, so a slow client never stalls the loop.
- Limits: frames over `MAX_FRAME` are rejected; at most 16 concurrent clients; a client that sends nothing for 10 seconds before `Hello` is dropped.
- Protocol change: rename `AppStat.today` to `total` (bytes since the daemon started). No release has shipped, so `PROTOCOL_VERSION` stays 1. `today` comes back with the history feature.

### CLI (`sluice top`)

- Connects, says `Hello`, then `Subscribe`. Each snapshot clears the screen with ANSI escapes and prints a table, sized to the terminal width when known. No TUI crate.
- `--json`: print each snapshot as one JSON line, no screen clearing.
- If there is no daemon (interactive mode): print "Sluice service is not running (start sluiced as administrator)" and retry every 2 seconds. Ctrl+C exits cleanly.
- If there is no daemon (`--json`): print the message to stderr and exit with code 1, so scripts don't hang. *(Builder's call.)*
- Protocol mismatch on `Hello` gets its own message in both clients: "Sluice service is version X, this client is version Y; update both". The shared client returns separate error kinds for "not running" and "version mismatch". *(Builder's call.)*
- Shared pieces go in a small client module in `sluice-ipc` (connect + hello + subscribe stream) so the CLI and GUI reuse it:
  - byte formatting: TS already has its own in `app/src/format.ts`
  - connect, hello and the subscribe stream

### GUI (`app/`)

- Tauri backend: on startup, spawn a task that connects with the shared client, subscribes, and emits:
  - a `snapshot` event for each `Snapshot`
  - a `daemon-status` event with `connected` or `disconnected`
- It reconnects every 2 seconds while disconnected.
- **Icons:** a Tauri command `app_icon(path) -> PNG data URL`. It extracts the executable's icon (Shell or `ExtractIconEx` API), caches it per path in memory, and falls back to a generic icon. It runs in the unelevated GUI process.
- Frontend:
  - Replace the demo feed in `App.tsx` with the event listener; keep `demo.ts` only for `pnpm dev` in a browser, where there is no Tauri.
  - Keep 60 samples of history per app on the client.
  - Draw the sparkline as an inline SVG polyline (cheap for 60 points). uPlot stays for the larger charts later.
  - Dim rows with zero current speed; show the "service not running" state.
  - Style it with Material Design 3 as set out in the v1 design (section 8.3): M3 colour roles and type scale as CSS tokens, dark-first with a light scheme, self-hosted Roboto Flex and Roboto Mono, and Sluice's own outline icon set (from the dashboard design) as inline SVG. *(User decisions, 2026-12-17.)*
- When the window closes, the backend task keeps running until the app exits. The tray and background behaviour belong to the later tray feature.

### Delivery

Two PRs, stacked *(builder's call)*:

- **PR 1** is on `feat/live-per-app-view` and includes this spec.
- **PR 2** branches from PR 1, so the app work does not wait for the merge. Once PR 1 is squash-merged, rebase PR 2 onto `main` and point it at `main`.
- Claude never merges; the user does.

1. **`feat: live per-app capture, IPC server and sluice top`**: capture, grouping, IPC server, CLI.
2. **`feat(app): live per-app table`**: Tauri backend subscription, icons, live table and sparkline.

## Constraints

- **Downloads:** the user's data quota means large downloads only between 00:00 and 07:00 (+05:30); small ones are OK during the day.
  - `ferrisetw 1.2.0` (with `windows 0.57`) and `interprocess 2.4.11` are already in the local cargo cache. Build with `--offline` where possible.
  - Any extra Windows API features needed (for example `Win32_UI_Shell` for icons) come from crates already cached. Check this before adding them.
- `unsafe` appears only in thin, commented FFI wrappers, in the crate that needs them:
  - `sluice-capture-win`: process lookup
  - `app/src-tauri`: icon extraction
  - `sluice-cli`: console VT mode and width
  
  The GUI and CLI must not depend on `sluice-capture-win` (that would pull in `ferrisetw`). The named-pipe security descriptor is built from the SDDL with `ConvertStringSecurityDescriptorToSecurityDescriptorW` in a thin wrapper. *(Builder's call; revised in the PR 1 review, R15.)*
- CI: the Windows runner is elevated, so an ETW smoke test can run there. Gate it behind `#[ignore]` and run it explicitly in CI. If it proves flaky, keep it manual.

## Testing

- **Unit tests:**
  - event id → direction/protocol mapping
  - loopback filter
  - accumulator drain
  - per-app aggregation, including PID reuse and the 10-second drop-off
  - IPC request handling over an in-memory duplex stream: hello mismatch, snapshot, subscribe stream, oversize frame
  - CLI table rendering from a fixed snapshot
- **ETW smoke test** (`#[ignore]`, admin): start capture, make a small loopback-excluded request (or UDP send to a non-routable LAN address), and assert a non-zero `ByteDelta` for the current PID.
  - It runs in CI on the elevated Windows runner from PR 1 (`cargo test -- --ignored` step). That is the automated proof that ETW works, because Claude's local shell is not elevated.
- **Admin checks are the user's hand-off.** The plan gives exact commands for:
  - running `sluiced` as admin
  - `sluice top` against a speed test
  - reading RAM and CPU (Task Manager details, or `Get-Process sluiced`)

  PR 1 opens with these numbers marked "pending" and must not be merged until they are filled in.
- **Manual:** run `sluiced` as admin and do a speed test. Rates in `sluice top` and the app match Task Manager's network column within about 10%. Record the RAM and CPU measurements in PR 1.

## Left to the builder

- Accumulator data structure and lock choice, as long as the callback stays cheap.
- Version-resource display names now or later; the file stem is acceptable for this feature.
- Exact CLI table layout and colours (use the GUI palette: download blue, upload orange, when the terminal supports colour).
- Whether the shared client lives in `sluice-ipc` behind a feature or in a new small crate.
