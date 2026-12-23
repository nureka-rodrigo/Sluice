# Sluice v1 design

Date: 2026-12-16, revised 2026-12-17.

This is the single reference for what Sluice is and how v1 is built. It merges the original project plan (written 2026-12-15, no longer in the repo) with the decisions from the product interview and from the work done since. Where the two disagreed, the interview decision wins and the original idea is kept as a later item or dropped, as noted.

Feature-level designs live next to this file (for example `2026-12-17-live-per-app-view-design.md`). They refine this document and must not contradict it; if one has to, update this document in the same change.

## 1. Summary

Sluice is a per-app network monitor and limiter, a GlassWire / NetLimiter alternative written in Rust with a modern GUI. It shows live and historical network usage per app and lets the user cap or block an app's bandwidth.

It aims to beat the incumbents on four things: **lighter**, **better looking**, **more capable**, **more trustworthy**. It is a product that may be sold, while staying fully open source.

**Platform verdict.** Windows and Linux are both feasible with a shared core, thin per-OS backends behind traits, and a web-tech GUI. v1 ships **Windows first**. The architecture keeps Linux an add-on rather than a rewrite: Linux crates exist and compile as stubs, and real Linux work starts after the Windows v1 release.

## 2. Who it is for

Standard PC users who use their PC regularly and want to see their real-time network usage, with extras on top: history, who each app talks to and, after v1, limits. They are not assumed to be gamers or network experts. Typical jobs:

- "Something is using my connection right now. Which app is it?"
- "How much did each app use today and this month?", including people on data caps that reset at a fixed time.
- "Which apps are talking to the internet, and to whom?"
- After v1: "Stop Windows Update / OneDrive from hogging the line while I work, stream or video call."

## 3. Goals, non-goals, anti-goals

### Goals (v1)

- Live per-app upload and download rates.
- A connections view: remote IP, port, protocol and owning app.
- History with rollups (per app, per day, per week), stored locally.
- A rich, polished Material Design 3 GUI (light and dark, following Windows) that feels native-fast, as in the dashboard mockup (§8.0).
- Windows 10/11 x64.

### Non-goals (v1)

- Linux release (stubs only; see section 6.2).
- macOS (needs Network Extension entitlements; revisit later).
- Limiting: per-app upload caps and a block toggle. They follow after v1, ahead of the other v1.x items. Limiting must not use the remote address until the live check of the remote end and port byte order is done (connections design, open item (a)).
- Download caps (need a driver; v1.x, see section 5).
- Deep packet inspection or logging of traffic content.
- Cloud sync, accounts, telemetry.
- ARM64 builds (file names already carry the architecture, so they can be added later without renaming).

### Anti-goals (a failure even if it works)

- Sluice adds latency or jitter to anyone's traffic, in games and video calls included.
- A heavy background footprint (the main complaint about GlassWire).
- A dated or cluttered UI.
- Any hidden data collection.

## 4. Product decisions

| Topic | Decision |
|---|---|
| Business model | Fully open source. Revenue from signed builds, support and donations. No licence keys in code |
| Donations | Buy Me a Coffee: `https://buymeacoffee.com/nureka.rodrigo` (sponsor button via `.github/FUNDING.yml`, README section, a small "Support Sluice" link in the drawer footer) |
| Licence | GPL-3.0-only (WinDivert's LGPLv3 is compatible) |
| Platforms | Windows 10/11 x64 first. Linux backends stay compiling stubs; real Linux work starts after Windows v1 |
| v1 public release (MVP) | Live per-app monitoring, connections view, history. No limiting and no kernel driver |
| v1.x, in order | Limiting (QoS upload caps, per-app block toggle), then Awareness, Deeper control, Deeper insight and Security watch (phases A to D, section 11) *(user decision for the groups and for Awareness first, 2026-12-22)* |
| Footprint | `sluiced` idle with ~50 active apps: under 30 MB RAM, under 1% CPU. Closing the window destroys the webview; the tray stays light |
| UI stack | Tauri 2 + SolidJS + TypeScript + uPlot |
| Visual design | Google **Material Design 3** (section 8.3) |
| Repo | Public on GitHub from day one: `nureka-rodrigo/Sluice` |

## 5. Rules that follow from the audience

1. **Sluice never adds latency to uncapped traffic.** With WinDivert, divert only packets of apps that have a cap (the filter is built from their flows); uncapped apps, including games, never pass through user mode.
2. **Anti-cheat compatibility is a release gate for WinDivert.** Lag-switch tools use WinDivert and some anti-cheats have flagged it. Test next to Vanguard, Easy Anti-Cheat, BattlEye and FACEIT before shipping it; keep it optional and off by default.
3. **Local only.** No telemetry, no account, no network calls home. Optional lookups (GeoIP, reputation, update checks) are opt-in. The GUI loads no remote fonts, scripts or images; everything is bundled.
4. **The privileged part is small and hardened.** Only `sluiced` runs elevated. Every byte a normal user can send it is bounded and validated (section 6.4).

## 6. Architecture

```
┌────────────────────────┐        ┌──────────────────────────────────┐
│  GUI (Tauri 2 + web)   │◄──────►│  sluiced  (privileged daemon)    │
│  CLI (sluice)          │  IPC   │                                  │
└────────────────────────┘        │  capture backend  → rate engine  │
   runs as normal user            │  limiter backend  ← policy store │
                                  │  SQLite history (rollups)        │
                                  └──────────────────────────────────┘
                                   Windows Service  /  systemd unit
```

- **Privileged daemon, unprivileged UI.** Only the daemon needs admin/root (ETW, QoS, WFP, later WinDivert, eBPF, tc). The UI never runs elevated. Elevation is requested once, by the installer (section 9).
- **Traits isolate the OS.** `Capture` emits per-process byte deltas; `Limiter` applies and removes a rule for an app; `AppResolver` maps a PID to an app. The core never touches OS APIs.
- **An "app" is an executable path**, normalised (case-folded, `\\?\` and device prefixes mapped to drive letters). Multi-process apps such as browsers appear as one row that lists its PIDs. PIDs 0 and 4 are "System"; processes that cannot be opened (exited, protected) are "Unknown". Splitting `svchost.exe` by service is later work.
- **Build per OS** with `cfg(target_os)`; each platform compiles only its own backend.

### 6.1 Windows backends

| Need | Approach |
|---|---|
| Per-process bytes in/out | ETW real-time session on `Microsoft-Windows-Kernel-Network` (GUID `7DD42A49-5329-4832-8DFD-43D979153A88`, keywords `0x30`), consumed with `ferrisetw`. TCP and UDP send/receive events carry PID and size. Needs admin. Fields are read at fixed offsets after a one-time layout check, so the event path does not allocate. Loopback is ignored |
| PID → app | `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`, cached by PID plus process creation time (so PID reuse is caught), 5-minute TTL |
| Connections list | `GetExtendedTcpTable` / `GetExtendedUdpTable` |
| Upload caps (first limiting release, after v1) | QoS policy per app (`New-NetQosPolicy -ThrottleRateActionBitsPerSecond`), driven via WMI/PowerShell. Outbound only, coarse, no driver |
| Download and upload caps (v1.x) | WinDivert: divert only capped apps' flows, token bucket per app, delay or drop. Signed driver, optional install component |
| Block app | Windows Firewall / WFP filter by app path |
| New-connection alerts (later) | WFP ALE events |

Not planned: a custom WFP callout driver (kernel code plus EV signing cost).

### 6.2 Linux backends (after Windows v1)

| Need | Approach |
|---|---|
| Per-process bytes | eBPF via `aya` (kprobes on TCP/UDP send/receive, or cgroup skb programs), aggregated by PID/cgroup in a BPF map. Target kernel 5.8+ (ring buffers, BTF) |
| Fallback capture | pcap plus `/proc/net/*` socket-inode → PID mapping (the nethogs approach) |
| PID → app | `/proc/<pid>/exe` (already implemented as `ProcAppResolver`) |
| Connections | netlink `sock_diag` or `/proc/net/*` plus `/proc/<pid>/fd` |
| Egress caps | cgroup v2 slice per app, packets marked by nftables socket-cgroupv2 match or eBPF, shaped by `tc` HTB (or fq with EDT) |
| Ingress caps | IFB device plus `tc`, or ingress policing |
| Block app | nftables rule on the app's cgroup |

Privileges: root, or `CAP_BPF`, `CAP_PERFMON`, `CAP_NET_ADMIN` from the systemd unit. To verify when Linux work starts: the exact nftables/tc recipe on cgroup v2, behaviour under Wayland and containers.

### 6.3 Capability matrix

| Feature | Windows | Linux |
|---|---|---|
| Per-app live rates | ETW (v1) | eBPF, fallback pcap + /proc (later) |
| History and graphs | Shared | Shared |
| Connections view | Win32 tables (v1) | sock_diag / procfs (later) |
| Per-app upload cap | QoS (first limiting release), WinDivert (v1.x) | tc HTB (later) |
| Per-app download cap | WinDivert (v1.x) | IFB + tc (later) |
| Block app | Firewall / WFP (v1) | nftables (later) |

### 6.4 IPC

- **Transport:** named pipe `\\.\pipe\sluice` on Windows, Unix domain socket on Linux, via `interprocess`.
- **Framing:** 4-byte little-endian length, then a JSON body. Requests are capped small; responses at 1 MiB. Switch to MessagePack only if size starts to matter.
- **Protocol:** the client sends `Hello { protocol, client_version }` first; the daemon answers `Hello` or a typed `VersionMismatch`. Then either request/response, or `Subscribe`, after which the daemon streams one `Snapshot` per second and the client only reads.
- **Pipe security (Windows):** the DACL is `D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x12008B;;;AU)`: network logons denied, SYSTEM and Administrators full, authenticated local users read/write but not allowed to create pipe instances. Remote clients are rejected. Clients connect at identification impersonation level and must check that the pipe's owner is Administrators or SYSTEM before trusting it, so a program that grabs the name while the service is stopped cannot feed them fake data.
- **Server limits:** at most 16 clients; `Hello` within 10 s; 60 s idle timeout in request mode; 10 s write timeout; a client that stops reading can never stall the daemon or hold its threads. Logs name only the request kind, never the content.
- **Unix socket permissions** (a `sluice` group) are decided with the Linux work.

### 6.5 Rate engine and snapshots

- The daemon ticks once a second: drain capture byte deltas, resolve PIDs to apps, update per-app rates (bytes/s) and running totals since the daemon started.
- An app with no traffic for 10 s drops off the live list; its totals are kept.
- Snapshots are capped in size (rows, PIDs per app, name and path length) so they always fit in one frame.
- Persisted "today" and history totals come from the history store (section 10), not from the in-memory totals.

## 7. Workspace layout

```
sluice/
├─ crates/
│  ├─ sluice-core/          # types, rate engine, app identity, traits (Capture, Limiter, AppResolver)
│  ├─ sluice-store/         # SQLite schema, rollups, retention
│  ├─ sluice-ipc/           # protocol types, framing, transport, shared client
│  ├─ sluice-capture-win/   # ETW capture, PID → app resolution, Win32 tables
│  ├─ sluice-capture-linux/ # stub now; aya eBPF + procfs later
│  ├─ sluice-limit-win/     # QoS, firewall/WFP, later WinDivert
│  ├─ sluice-limit-linux/   # stub now; tc, nftables, cgroups later
│  ├─ sluice-daemon/        # `sluiced`: wiring, IPC server
│  └─ sluice-cli/           # `sluice`: scriptable CLI with JSON output (`info`, `top`)
├─ app/                     # Tauri 2 app (src-tauri) + SolidJS front end
└─ docs/
```

The GUI and CLI must not depend on capture or limit crates; they talk to the daemon only.

### Tech stack

| Layer | Choice |
|---|---|
| Language | Rust stable, edition 2021, MSRV 1.89 |
| Async runtime | `tokio` (the daemon uses a small current-thread runtime to meet the footprint budget) |
| Windows APIs | `windows-sys` for thin FFI; `ferrisetw` for ETW |
| Packet interception (v1.x) | `windivert` |
| eBPF (later) | `aya` |
| IPC | `interprocess`, `serde`, `serde_json` |
| Storage | `rusqlite` (bundled, WAL mode) |
| GUI | Tauri 2, SolidJS, TypeScript, Vite, `uPlot` for charts, inline SVG for sparklines |
| Logging | `tracing` |
| Packaging | Tauri bundler: NSIS/MSI and portable ZIP (Windows); `.deb`, `.rpm`, AppImage (Linux, later) |

`unsafe` is allowed only in thin, commented FFI wrappers.

## 8. GUI

### 8.0 Target UI (user mockup, 2026-12-17)

The finished v1 app should look and feel like this: a rich Material Design 3 dashboard, not a bare table. Reference image: [`docs/design/2026-12-17-dashboard-mockup.png`](../../design/2026-12-17-dashboard-mockup.png), a screenshot of the app (dark theme. The light theme uses the same layout). It replaced the original mockup on 2026-12-23.

![Sluice dashboard](../../design/2026-12-17-dashboard-mockup.png)

**App shell**
- **Navigation drawer** (M3 standard drawer, always visible on desktop widths; collapses to a navigation rail on narrow windows):
  - Sluice logo and name.
  - Destinations: **Live** (the dashboard), **Apps** and **Connections**. **History** and **Settings** are added as their phases land.
  - **Support Sluice** at the bottom.
  - The drawer can be collapsed by hand to a rail (the menu button and the icons; the logo hides so it never jumps) and opened again. The state is remembered *(user decision, 2026-12-17)*.
  - There is no trust card. The drawer does not show the daemon's footprint. The daemon still reports its own memory and CPU in the snapshot (`daemon` field), but the GUI does not show them for now.
- **Top app bar:**
  - The page title.
  - A search field: "Search apps, hosts or IPs". It filters the current screen.
  - Range segmented buttons: **Live · 1 h · 24 h · 7 d**. Live reads the snapshots; 1 h, 24 h and 7 d read history.
  - A notifications bell that opens the alerts.
  - The "Support Sluice" link (§8.1) sits in the drawer footer.
  - A **theme toggle** (sun/moon) at the far right. The theme follows Windows until the toggle is pressed. Then the choice is remembered. Settings will later offer "Follow Windows" to go back *(user decision, 2026-12-17)*.

**Live dashboard**
1. **Four stat cards**, each with a tonal icon:
   - **Download** rate, with "Peak today".
   - **Upload** rate, with "Peak today".
   - **Active connections** (live), with "across N apps": open TCP connections plus UDP flows with traffic in the last 30 s, listeners not counted. Clicking it, or Enter or Space on it, opens Connections. "N countries" still needs the opt-in, offline GeoIP database (rule 3); without it the card shows apps only.
   - **Used this month**, or "Since sluiced started" without history. Limited apps have no card: the Top apps header counts them *(user decision, 2026-12-22)*.
2. **Network activity chart:**
   - Download as a filled area and upload as a line, on a shared axis. Both lines are solid and the same weight; colour tells them apart.
   - A legend, and the last 10 minutes in Live mode. Other ranges come from history.
   - Drawn with `uPlot`.
   - The y-axis adapts to the traffic: the top is a nice value just above the busiest point, with 4–6 gridlines and one unit for the whole axis.
   - An **Expand** button on the card opens the same live chart in a large dialog (about 90% of the window). Esc, the close button or a click outside closes it.
3. **Top apps card:**
   - Each row shows the app icon (letter avatar fallback), name, and ↓/↑ rates.
   - An **upload cap chip** ("No cap" / "↑ 2 Mbps") that opens the limit control.
   - A **Block** switch.
4. **Recent alerts card** with inline actions and "Clear all":
   - Upload hog: "OneDrive is uploading at 18 Mbps — could add lag to your game", with **Ignore** and **Cap upload**.
   - New app online: "New app went online: sync-helper.exe — connecting to 185.199.108.4", with **Allow** and **Block**.
   - Data spike: "2.1 GB downloaded in 10 minutes — mostly Steam", with **Details**.
5. **Used this month card:**
   - The total (for example "412 GB since Dec 1").
   - A download/upload split bar with a legend.
   - The line "History is stored on this PC only."
   - The month start follows the data-quota reset day once the data plan exists (phase A).

**Units** *(user decision, 2026-12-17)*:
- Rates default to **bits per second** (Mbps, Kbps), matching ISP plans and the mockup.
- Volumes are shown in **bytes** (MB, GB).
- Settings has a "Speed units" choice: bits per second (the default) or bytes per second. It changes every speed in the tables, rate cards, peak notes and charts. Amounts of data stay in bytes, and the `sluice top` CLI keeps its own format.
- The GUI and `sluice top` show bits per second (since the dashboard shell).

**What each part needs.** The mockup is the target for the finished v1, not one release:

| Part | Needs |
|---|---|
| Shell, drawer, top bar, Live dashboard stat cards (rates), activity chart (Live), top apps (rates) | Phase 2 (GUI v1) on today's data, plus peak-today and daemon self-stats in the snapshot |
| Active connections card, Connections screen | Connections view (phase 2, done) |
| Ranges 1 h / 24 h / 7 d, Used this month, History screen | History (phase 3) |
| Upload cap chip, Block switch, blocked count | Limiting and block (phase 4, after v1; hidden until then) |
| Recent alerts, bell | Alerts (phase A) |
| Countries | Opt-in GeoIP |

Until a part's data exists, it is hidden, not shown empty or faked.

### 8.1 Screens

1. **Overview (Live dashboard):** as in §8.0: stat cards, activity chart, top apps, alerts, monthly usage.
2. **Apps:** table of apps with icon, download and upload rate, total, 60-second sparkline, connection count; expandable process list; inline limit control (slider plus preset chips) and a block toggle.
3. **Connections:** live list with remote host/IP, port, protocol, owning app and state; host names come from Windows DNS events, with no reverse DNS lookups *(user decision, 2026-12-17)*; optional, opt-in GeoIP.
4. **History:** per-app and per-day charts, range picker, export to CSV/JSON.
5. **Alerts (later):** new-app and unusual-upload alerts (phase A, `2026-12-22-awareness-design.md`), first-time connection prompts (phase B).
6. **Settings:** autostart, data retention, theme, language, service status with Repair and Uninstall. Built for v1 (`2026-12-19-settings-screen-design.md`): the service card with Repair, Start, Stop and Uninstall, the theme as Follow Windows, Light or Dark, Open Sluice when I sign in, and retention shown read-only. Editing retention and the language setting come after v1.

The drawer footer always carries a small, muted "Support Sluice" link that opens the donation page in the default browser.

### 8.2 Behaviour

- The GUI shows a clear banner when the service is not running or is a different version, and recovers by itself (retry every 2 s).
- Tables update at most once a second. Charts use canvas (`uPlot`); sparklines use inline SVG.
- Closing the window destroys the webview; the tray (later) stays light.
- Tray icon with a mini live graph and a global hotkey for a quick view (later).

### 8.3 Visual design: Material Design 3

The GUI follows Google's Material Design 3 (Material You) guidelines: <https://m3.material.io>.

- **Theme:** light and dark schemes with the same layout. The default follows the Windows theme *(user decision, 2026-12-17)*; the top-bar toggle (§8.0) and, later, Settings can force either. The scheme is chosen by `data-theme` on the root element, set from the saved choice or, without one, from Windows. Colours come from an M3 tonal palette generated from one seed colour, `#0B57D0` (the design's blue), used through M3 colour roles (`primary`, `on-primary`, `surface`, `surface-container-*`, `on-surface-variant`, `outline-variant`, `error`, …) exposed as CSS custom properties (`--md-sys-color-*`). No hard-coded colours in components.
- **Traffic colours:** download and upload keep fixed, colour-blind-safe hues (blue and orange) in every theme, tuned for contrast on M3 surfaces; they are extra roles (`--sluice-down`, `--sluice-up`), not the brand colour.
- **Type:** the M3 type scale (`display`, `headline`, `title`, `body`, `label`) as `--md-sys-typescale-*` tokens. Roboto Flex for text and Roboto Mono (tabular figures) for rates and byte counts, **self-hosted** in the app bundle; no Google Fonts CDN.
- **Shape, elevation, state:** M3 corner shape scale, tonal elevation (surface tint) rather than heavy shadows, and M3 state layers for hover, focus and pressed. Visible focus rings for keyboard use.
- **Components:** built in SolidJS following M3 specs: top app bar, navigation rail (one destination per screen), data table, filled/tonal/text buttons, chips (limit presets), slider (limit), switch (block toggle), banner (service status), snackbar, dialogs, menus, tooltips. No component library: Material Web is web-components based and would add weight and a dependency to fetch; the M3 token set and component specs are enough for a small app.
- **Icons** *(user decision, 2026-12-17)*:
  - UI icons are the mockup's own outline set, drawn inline as SVG: a 24 px grid, 2 px round strokes, `currentColor`, no fill. They replace Material Symbols.
  - The Sluice logo is the mockup's mark: two signal arcs over a dot on a mast. It is used in the drawer and as the app and tray icon.
  - Apps show the executables' own icons.
- **Motion:** M3 easing and duration tokens, applied to transitions and charts only; respects `prefers-reduced-motion`.
- **Density:** dense but calm. Tables use M3 compact density; numbers are monospace and right-aligned.
- **Accessibility:** WCAG 2.1 AA contrast, full keyboard navigation, readable at 125–150% scaling.

### 8.4 Traffic analytics (target for the finished app)

*(User decision, 2026-12-17.)* The finished app offers **at least** what GlassWire's Traffic Monitor tab does. It is the bar to meet, not a design to copy: Sluice keeps its own look (§8.3) and its own rules (§5). It is a target, not the next build; each part lands with the phase that brings its data.

What it covers:

- **A large traffic graph.**
  - Download and upload over time.
  - A range picker, from 5 minutes up to the longest range History keeps.
  - A time scrubber under it: a strip showing the whole range, with handles to pick the window.
  - Totals for the selected window: download, upload and both together.
- **Filters.**
  - Narrow the graph and every list to one or more apps, hosts or traffic types.
  - Clear them in one step.
- **Usage lists for the selected window, side by side:**
  - **Apps:** bytes per app.
  - **Hosts:** bytes per remote host (name when known, else the IP), with the app that talked to it.
  - **Traffic type:** bytes per protocol or service (HTTPS, DNS, mDNS, SSDP and so on), from protocol and port.
  - Every row has a bar scaled to the largest row and shows its share of download and upload.
- **WAN and LAN split:** bytes to the internet and bytes to the local network, shown separately.
- **Countries (optional):** a map or list of traffic by country. It needs the opt-in, offline GeoIP database (rule 3) and stays off without it.

What it needs underneath:

| Part | Needs | Phase |
|---|---|---|
| Graph and range picker | Stored per-minute totals | History (3) |
| Time scrubber | Stored totals for the whole range | History (3) |
| Apps list for a window | Per-app rollups (already planned, §10) | History (3) |
| Hosts list | Remote address per packet from ETW (now kept per flow), host names from Windows DNS events (no reverse DNS), and per-host rollups | Connections (2), then History (3) |
| Traffic type list | Protocol and port per flow, mapped to a service name | Connections (2), then History (3) |
| WAN/LAN split | Classify the remote address. Loopback flows are dropped and never listed; Local means RFC 1918 private, link-local, multicast, broadcast, CGNAT `100.64.0.0/10`, IPv6 unique-local `fc00::/7` and IPv6 link-local `fe80::/10`; everything else is Internet | Connections (2) |
| Filters | The same rollups, keyed by app, host and type | History (3) |
| Countries | Opt-in GeoIP | After History |

Design and decisions: `2026-12-18-traffic-analytics-design.md`. It builds in two PRs: rollups, lists and WAN/LAN first; the scrubber and filters second. History becomes the Traffic screen.

Storage note: per-host and per-type rollups multiply rows, so §10's schema needs rollups keyed by app, host and type, and the retention settings must cover them. The daemon's footprint budget (§4) still holds.

## 9. Installation and administrator permission

Principle: **ask for elevation once, in the setup wizard, explain why, and never at every launch.** The installer sets up the privileged service; the GUI always runs as a normal user.

### Windows installer (per-machine)

1. A welcome page explains in plain words why administrator rights are needed: reading per-app network activity, installing the background service and, optionally, the limiting driver.
2. One UAC prompt, when setup starts: a per-machine NSIS installer elevates at launch, before the welcome page.
3. Components: core monitoring service (required); download-limiting driver, WinDivert (optional, unchecked, v1.x); start with Windows; shortcuts.
4. The installer registers `sluiced` as a Windows service (automatic start, LocalSystem or a restricted service account) and sets up what it needs.
5. The uninstaller removes the service, driver, firewall/QoS rules and, optionally, the history database.

### Portable ZIP

- On first launch the app sees the service is missing and shows a first-run screen: "Install the background service?", with one button that triggers one UAC prompt.
- If the user declines: a limited mode with the connections list and totals that need no admin rights; live per-app rates and limits are disabled and clearly explained.

### In-app behaviour

- On every start the GUI checks the service: running; installed but stopped (offer "Start"); missing (offer "Set up"). No silent elevation, ever.
- Settings shows service status with Repair and Uninstall.
- Any later action that needs more privilege (for example adding the driver after skipping it) raises its own prompt that explains what it will do.

The service itself is built (`sluiced install | uninstall | start | stop | status | setup`, designs `2026-12-18-service-plumbing-design.md` and `2026-12-19-first-run-setup-design.md`). The GUI's banner reads the service state and offers Set up or Start with one UAC prompt; Set up runs `sluiced setup`, which copies `sluiced.exe` into Program Files when it runs from anywhere else. Until the installer exists, that is the first-run path, and developers can also start `sluiced` by hand from an elevated terminal, or run `pnpm dev:live`.

### Linux (later)

`.deb`/`.rpm` post-install enables `sluiced.service` with only the capabilities it needs; AppImage uses a first-run `pkexec` setup; the socket belongs to a `sluice` group the installer offers to add the user to.

## 10. History and storage

- SQLite in WAL mode, owned by the daemon, in the machine-wide app data folder.
- Per-minute rows per app, rolled up to per-day; per-week is computed from per-day.
- Retention defaults are left to the builder (section 18); Settings exposes them.
- Traffic detail (per app, remote host, traffic type and scope, see §8.4) is kept per minute for 24 hours, per hour for 31 days and per day for 730 days.
- Export to CSV and JSON from the History screen and the `sluice` CLI.

## 11. Roadmap

Estimates assume part-time work.

| Phase | Deliverable | Exit criteria | Status |
|---|---|---|---|
| 0. Spike | ETW capture on Windows | Per-process numbers match OS counters | Folded into phase 1 |
| 1. Live monitor | `sluiced` with ETW capture, IPC, `sluice top` | Per-app rates within 10% of Task Manager; daemon within the footprint budget | Done |
| 2. GUI v1 | Tauri app in Material Design 3: Apps live table, then the dashboard shell (§8.0), then Connections | Smooth live updates; unprivileged UI talks to the daemon | Done, pending an elevated live check (see the connections design doc, Open items). Apps live table, dashboard shell and Connections (host names from Windows DNS events, no reverse DNS; IPC protocol 3). Still to come in this area: countries (opt-in GeoIP) and the per-host and traffic-type rollups (with History) |
| 3. History | SQLite rollups, History screen, export | Data survives restart; retention works | Done. History survived a reboot with the daemon running as a service (live check, 2026-12-19). Per-minute and per-day rollups, ranges 1 h / 24 h / 7 d on the dashboard, Used this month, History screen with CSV export; IPC protocol 4. JSON export and command line history followed |
| Traffic analytics (§8.4) | Graph with ranges, scrubber and filters; Apps, Hosts and Traffic type lists; WAN/LAN split; optional countries | Lists add up to the graph's totals for any window; footprint budget holds | After History; design `2026-12-18-traffic-analytics-design.md`: PR 1 (rollups, lists, WAN/LAN) and PR 2 (scrubber and filters) are merged, pending checks by hand |
| 4. Limiting | QoS upload caps, block toggle, limit UI | Caps hold within ~10% of target in `iperf3` tests | In progress, after v1; design `2026-12-22-limiting-design.md`. PR 1 (block with Windows Firewall, IPC protocol 7) is merged (PR #45) and survives a restart, with other checks by hand pending. PR 2 (upload caps with a Windows QoS policy, IPC protocol 8) is built, pending checks by hand. Rules match the program path only, never the remote address (connections design, open item (a)). |
| A. Awareness | Tray icon with mini graph and quick popup; data plan (reset day and time, warnings, forecast); new-app and unusual-upload alerts; weekly summary. Design `2026-12-22-awareness-design.md` | Alerts fire reliably; the tray-only process holds its budget | In progress. PRs A1 (tray), A2 (data plan) and A3 (alerts and weekly summary) are built, pending checks by hand |
| 6. Installer and release | Setup wizard with one admin prompt, portable first-run setup, release pipeline, signing, checksums, docs | A tagged release has every installer; clean install, repair and uninstall work; the GUI never needs elevation after setup | In progress. PR 1 (service plumbing: the `sluiced` service commands, service mode, locked data folder, log file) is built and live-checked (PR #24); design `2026-12-18-service-plumbing-design.md`. PR 2 (first-run flow: `sluiced setup`, the service state in the GUI, the Set up and Start banner) is built and live-checked with a real UAC prompt (PR #26, 2026-12-19); design `2026-12-19-first-run-setup-design.md`. PR 3 (Settings screen: service Repair, Start, Stop and Uninstall, theme preference, speed units, open at sign-in) is merged (PR #28) and pending a live check; design `2026-12-19-settings-screen-design.md`. PR 4 (the NSIS installer `Sluice_<version>_x64-setup.exe`: per-machine, sets up the service, upgrades in place, refuses downgrades and uninstalls keeping history, with a CI job that tests all of it for real) is merged (PR #31) and its CI job passed, pending a by-hand check of the interactive pages; design `2026-12-19-nsis-installer-design.md`. PR 5 (the release pipeline: a draft release holding the setup file, the portable ZIP and `SHA256SUMS.txt` with attestations, built by `scripts/package-release.ps1`, which CI also runs) is built, pending the first real release, `v0.1.0`, unsigned; design `2026-12-19-release-pipeline-design.md`. Still to come: code signing through SignPath Foundation, then `v1.0.0` |
| B. Deeper control | Lockdown button; profiles that switch by network; schedules and limit presets; per-app quota with auto cap; download caps (WinDivert); priority mode for calls (was Game mode); ask to connect | Per item; WinDivert gated on the anti-cheat test (rule 2) | In progress. Schedules (`2026-12-22-schedules-design.md`), per-app quotas (`2026-12-22-quota-design.md`), lockdown (`2026-12-23-lockdown-design.md`) and blocking of new programs (`2026-12-23-block-new-design.md`) are built, and so are limit profiles (`2026-12-23-profiles-design.md`), pending checks by hand |
| C. Deeper insight | `svchost` split by service; click a spike to see the cause; countries and map (offline GeoIP, opt-in); ping and dropout log; per-app ping; JSON export; history in the CLI | Per item | JSON export, CLI history, click a spike, the ping and dropout log, per-app ping, the `svchost` split (`2026-12-23-service-names-design.md`) and countries (`2026-12-23-countries-design.md`) are built, pending checks by hand. The map is not built |
| D. Security watch | Unsigned or changed program warning; DNS, proxy and hosts file change alerts; devices on the network with a new-device alert; evil-twin Wi-Fi detection; tracker and malware blocklists (downloads opt-in, rule 3) | Per item | DNS, proxy and hosts alerts, the unsigned program warning, the new-device alert (`2026-12-23-new-device-design.md`), marking of listed hosts (`2026-12-23-blocklist-design.md`) and the look-alike Wi-Fi warning (`2026-12-23-wifi-design.md`) are built, pending checks by hand |
| Linux | Backends from section 6.2, packages | Linux parity with Windows monitoring | After Windows v1 |

**MVP = the v1 public release** in section 4: phases 1–3 plus the installer (phase 6). Limiting (phase 4) follows after v1, then phases A to D, which together are the v1.x work. The order of B, C and D is a proposal and may change. Releases stay manual until the MVP.

- **Not planned:** remote administration (it would open a LocalSystem service to the network), an own VPN or secure DNS (a different product), inspecting traffic content (already a non-goal).
- **Ask to connect:** without a kernel callout driver (not planned, section 6.1) a connection cannot be held while the user answers. It can only be blocked first and asked about after.
- **Alerts and the tray:** notifications need something running in the user's session, so the tray comes first in phase A.

## 12. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Limiting accuracy and complexity | High | Separate phase, after v1; QoS first; measure with `iperf3` |
| WinDivert: driver signing, antivirus false positives, anti-cheat flags | High | Optional and off by default; anti-cheat release gate; signed installers; no-driver mode |
| The elevated daemon is an attack surface | High | Restricted pipe DACL, no remote clients, owner check by clients, bounded frames and timeouts, least privilege, logs without content |
| Mapping traffic to the right process (short-lived processes, UDP) | Medium | Event sources that carry the PID (ETW); cache keyed by PID plus creation time; "Unknown" when a process cannot be opened |
| Users distrust or decline the admin prompt | Medium | Explain why in the wizard; optional driver; limited mode; open source |
| SmartScreen / antivirus warnings | Medium | Code signing (SignPath Foundation or Azure Trusted Signing), checksums, attestations, README guidance |
| WebView performance | Medium | Canvas charts, ≤1 Hz table updates, webview destroyed on close |
| Scope creep | Medium | Hold the non-goals; ship monitoring first |
| Linux: eBPF/BTF availability | Medium (later) | procfs/pcap fallback; documented minimum kernel |

## 13. Testing

- **Unit and integration tests** for every crate. Windows tests that need admin (ETW session, pipe DACL, IPC serving) skip when unelevated and run for real on CI, whose Windows runner is elevated.
- **Accuracy:** large downloads and `iperf3` against Task Manager / OS counters; target within 10%. Include a steady low-rate app (a game or voice chat) to catch jumpy rates.
- **Footprint:** RAM and CPU of `sluiced` at idle with ~50 apps, recorded before each feature PR that touches the daemon merges.
- **Limiter:** measured throughput against the configured cap at several rates.
- **Windows matrix:** Windows 10 22H2 and Windows 11, with Defender on.
- **CI (GitHub Actions):** Windows job (fmt, clippy `-D warnings`, tests, ETW smoke test, front-end build and tests), Linux job (core, IPC and stubs), `cargo-deny`. Runs on every pull request.

## 14. Repository, contributions and releases

- `main` is protected: changes land only through squash-merged pull requests with green CI and Conventional Commit titles.
- **Versioning:** semantic versions through release-please, tags `vX.Y.Z`, starting at `0.1.0`. There is no `dev` branch: release-please's open release PR is the gate, and a person always merges it (the service runs as LocalSystem and a bad tag is permanent, so it is never auto-merged). The first release, `v0.1.0`, is cut by hand with the Release workflow started manually. After it ships, the workflow also runs on every push to `main` so the release PR stays current, and the rest is automatic: version, changelog, tag, installer and portable ZIP builds, `SHA256SUMS.txt` and attestations on a draft release that is published once the assets are good.
- **Release assets (from phase 6):**

| Environment | File (example) | Notes |
|---|---|---|
| Windows x64, installer | `Sluice_0.1.0_x64-setup.exe` | Setup wizard with one admin prompt. Recommended |
| Windows x64, portable | `Sluice_0.1.0_x64-portable.zip` | First-run service setup or limited mode |
| Debian/Ubuntu (later) | `sluice_0.1.0_amd64.deb` | Enables the systemd service |
| Fedora/openSUSE (later) | `sluice-0.1.0-1.x86_64.rpm` | Same |
| Any Linux (later) | `sluice_0.1.0_amd64.AppImage` | First-run `pkexec` setup |
| Everyone | `SHA256SUMS.txt` | Checksums |

- **Trust:** code signing (SignPath Foundation, free for qualifying open-source projects, or Azure Trusted Signing); GitHub artifact attestations for provenance; build-from-source instructions in the README; WinDivert licence and source link shipped with the driver.
- **Updates:** Tauri updater with a signed `latest.json` per release (opt-in check, rule 3); updates reuse the installed service, so no second admin prompt unless the service or driver changes. `winget` after the first stable release.

## 15. Differentiators

- Safe for everyday use by design: no added latency for uncapped apps (calls and games included), anti-cheat-tested driver, priority mode for calls (phase B).
- Light: tight footprint budget, the window fully closes.
- Scriptable CLI with JSON output (`sluice info --json`, `sluice top --json`).
- Fully local and open source: no telemetry, no account, clear permissions model.
- Later: per-app anomaly detection (an app whose upload suddenly exceeds its own baseline); opt-in reputation lookups for remote IPs.

## 16. Resolved questions

| Question (from the original plan) | Answer |
|---|---|
| Is Linux required for v1? | No. Windows first; Linux after the Windows v1 release |
| Is a bundled kernel driver acceptable? | Not in v1. WinDivert comes in v1.x as an optional component |
| Portfolio project or product? | A product that may be sold, fully open source from day one |
| Licence? | GPL-3.0-only |
| Name? | Sluice |

## 17. Approaches considered

### Windows limiting

| Approach | Trade-off | Verdict |
|---|---|---|
| QoS policies (no driver) | Upload only, coarse; no driver, no anti-cheat risk | **First limiting release** (after v1) |
| WinDivert (bundled signed driver) | Upload and download; driver, antivirus and anti-cheat risk; user-mode packet path | v1.x, optional |
| Custom WFP callout driver | Best control; kernel code and EV signing cost | Not planned |

### GUI framework

| Option | Trade-off | Verdict |
|---|---|---|
| Tauri 2 + SolidJS + TypeScript | Polished, small binaries, Rust backend, same UI on both OSes; WebView differences | **Chosen** |
| egui / eframe | Pure Rust, quick; hard to make it look designed | Prototype only |
| Slint | Native feel; smaller ecosystem, licence terms | Not chosen |
| GPUI | Very fast; young, Linux less settled | Revisit later |

### GUI visual system

| Option | Trade-off | Verdict |
|---|---|---|
| Material Design 3 with own SolidJS components and M3 tokens | Recognisable, documented system; accessible defaults; no extra runtime dependency | **Chosen** |
| Material Web (`@material/web`) components | Ready-made M3 components; web components inside a SolidJS app, larger bundle, an extra dependency | Not chosen |
| Tailwind plus Radix/shadcn-style primitives (original plan) | Flexible; no shared design language, more design work | Replaced by M3 |

## 18. Left to the builder

- IPC encoding stays JSON until size matters, then MessagePack.
- `svchost.exe` service-name splitting.
- History retention defaults (per-minute vs per-day rows).
- Tray: Tauri tray in the GUI process with no window, or a separate tiny tray process; whichever meets the footprint budget.
- The M3 seed colour and the exact tones of the traffic colours, within the contrast rules in section 8.3.
