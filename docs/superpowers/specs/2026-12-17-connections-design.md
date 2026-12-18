# Connections screen: design

Date: 2026-12-17. Status: approved by the user ("go ahead"); implemented; live elevated checks pending, see Open items.
Parent spec: `2026-12-16-sluice-v1-design.md` §6.1, §8.0, §8.1 (Connections), §8.4 (traffic analytics).

## Intent

A live list of every open connection on the PC: which app owns it, the remote host (name and IP), port, protocol, state, and how much it is moving right now. It finishes phase 2 and lays the ground for the per-host and WAN/LAN parts of the traffic analytics target (§8.4): the service starts keeping traffic per remote host instead of throwing the address away.

Audience: gamers and home power users (§2) who want to see who each app talks to.

## Goals

- A Connections screen in the drawer, after Live and Apps.
- Each row: app (icon and name), remote host (name when known, IP under it), remote port, protocol (TCP/UDP), state, live ↓ and ↑ rate, time open.
- Busiest first by default; every column sorts.
- The top-bar search filters by app name, host name or IP.
- A toggle groups rows under their app.
- Filter chips: **TCP · UDP** and **Internet · Local network**.
- A closed connection stays 10 seconds, greyed, then leaves.
- Dashboard: the "Apps online" card becomes **Active connections**: "N" with "N apps" under it. Clicking it opens the Connections screen.

## Non-goals (this build)

- Countries (opt-in GeoIP, later).
- History of connections (phase 3).
- Reverse DNS (PTR) lookups. Not done, not offered (user decision: names come from Windows DNS events only).
- Closing or blocking a connection (the block switch comes with Limiting, after v1).
- Splitting `svchost.exe` by service.

## Anti-goals

- Extra network traffic from Sluice (rule 3: local only).
- Breaking the daemon footprint budget (<30 MB RAM, <1% CPU idle with ~50 apps).
- Sending the full connection list every second when no one is looking at it.
- Allocation on the ETW event path (§6.1).

## Approaches considered

**Host names** (user picked 1):
1. **Windows DNS events only.** The daemon listens to `Microsoft-Windows-DNS-Client` and remembers which names resolved to which IPs. Real names, the ones apps asked for (`safebrowsing.googleapis.com`), no extra traffic. IPs that no app looked up by name stay bare.
2. Reverse DNS. Names for almost every IP, but extra queries leave the PC, names are often infrastructure names (`…1e100.net`), and it is slower. Rejected.
3. DNS events first, reverse DNS as an opt-in fallback. More complete, one more setting. Rejected for now; can be added later without changing anything here.

**Where the list comes from:**
1. **ETW traffic plus the Windows connection tables (chosen).** ETW gives bytes per flow (it already carries addresses and ports); `GetExtendedTcpTable`/`GetExtendedUdpTable` give state, listening sockets and connections that are open but idle.
2. Tables only. No traffic per connection, so no rates, and no base for §8.4. Rejected.
3. ETW only. No state and no idle or listening sockets. Rejected.

**How the GUI gets the list:**
1. **On demand (chosen).** The snapshot carries only counts. The full list streams only to a client that asks for it, while the Connections screen is open.
2. In every snapshot. Simple, but up to thousands of rows every second whether or not anyone looks. Rejected.

## Design

### Data the daemon keeps

- **Flow key:** owning PID, protocol, local port, remote IP, remote port.
- **Per flow:** bytes down and up (this tick and total), first seen, last seen, state (TCP from the table; UDP has none).
- **Sources:**
  - ETW Kernel-Network send/receive events (existing session). Read the ports too: they follow `saddr` in the payload (`dport`, `sport`, u16, network byte order, after a one-time layout check like the existing one). Loopback stays ignored.
  - TCP/UDP owner-PID tables, polled once per tick (1 s). Rows found there without traffic appear with zero rates. TCP state comes from here. UDP and TCP listeners are listed as "Listening" with no remote end.
- **Ageing:** a flow with no traffic and no table row is marked closed, kept 10 s, then dropped.
- **Host names:** a second ETW provider, `Microsoft-Windows-DNS-Client` (GUID `1C95126E-7EEA-49A9-A3FE-A378B03DDB4D`), query-completed events. Each answer IP maps to the queried name. Cache: IP → name, last answer wins, capped (builder picks the size, a few thousand entries) and aged (names older than a day dropped). Parsing happens off the hot path; the DNS event rate is low.
- **WAN/LAN:** an address is **Local network** when it is private (RFC 1918), link-local, unique-local IPv6 (fc00::/7), multicast or broadcast; everything else is **Internet**. Loopback never reaches the list.

### IPC (protocol 3)

- `Snapshot` gains `connections: ConnectionCounts { total: u32, apps: u32 }`. Listening sockets do not count as connections.
- New request `SubscribeConnections` / `UnsubscribeConnections`. While subscribed, the daemon adds a `Connections` frame each tick with every live and recently closed flow:
  - app id and name, PID, protocol, state, local port, remote IP, remote port, host name (optional), scope (`internet` | `local`), rate down/up (bytes/s), first-seen time, closed (bool).
  - Capped at 2,000 rows, busiest first, within the frame budget; the frame says how many were left out.
- `PROTOCOL_VERSION` becomes 3; the mismatch banner (now naming protocols) covers stale services.

### GUI

Drawer order: **Live, Apps, Connections**. Icon: a new outline icon in the same style (two nodes and a link), distinct from the others.

```
 Connections   [Search apps, hosts or IPs]              [TCP][UDP] [Internet][Local]  [Group by app]
 ┌──────────────────────────────────────────────────────────────────────────────────────────────┐
 │ App            Remote host                   Port  Proto  State        ↓ Down    ↑ Up   Open  │
 │ (S) Steam      cdn.steamcontent.com          443   TCP    Established  21.4 Mbps 92 Kbps 3m  │
 │                203.0.113.40                                                                  │
 │ (C) Chrome     safebrowsing.googleapis.com   443   TCP    Established  4 Kbps    1 Kbps  12s │
 │ (V) VALORANT   192.0.2.7                     7091  UDP    —            180 Kbps  96 Kbps 21m │
 │ (D) Discord    — (listening)                 50000 UDP    Listening    —         —       1h  │
 └──────────────────────────────────────────────────────────────────────────────────────────────┘
```

- Fixed-width number columns (same rule as Top apps).
- Grouped view: one header row per app with its connection count and summed rates; rows under it.
- Closed rows: greyed, no rates, for 10 s.
- Empty and disconnected states as the Apps screen has them. Demo mode (outside Tauri) generates plausible connections.
- The list subscribes only while the screen is shown.

Dashboard: "Apps online" card → "Active connections", value = total, subline "N apps", clickable (keyboard too) to open Connections.

## Constraints

- Everything in the parent spec's Global Constraints (MSRV 1.89, M3 tokens, bits/s for rates, WCAG AA, no remote resources, no allocation on the ETW event path, footprint budget).
- New dependencies only if unavoidable; downloads only 00:00–07:00 (if a crate is needed, that step waits for the window).

## Left to the builder

- Exact DNS-Client event ids and field parsing (query-completed carries the name and a result string of IPs).
- The DNS cache size and the internal data structure for flows.
- How the demo data generator shapes connections.
- Sorting tie-breaks; the exact "time open" format (`12s`, `3m`, `1h 4m`).

## Builder check answers *(calls made by Claude after the check; the user can overrule any)*

1. **Asking for the list.** A client opens a **second pipe connection**: `Hello`, then `SubscribeConnections`. That stream carries only `Connections` frames, one per tick. Closing it unsubscribes, so there is no `Unsubscribe` request. The existing snapshot subscription stays one-way and unchanged. The GUI opens the second stream while the Connections screen is shown and closes it when the user leaves. It counts toward the 16-client cap.
2. **Flow cap.**
   - The flow table holds at most **8,192 flows**, in a preallocated table, so the ETW event path never allocates.
   - When the table is full, new flows are not tracked. Their bytes still count in the per-app rates, which keep coming from the existing accumulator, unchanged.
   - The frame reports `untracked: u32`.
3. **What counts, and when a flow closes.**
   - **TCP rows listed:** every state except `TIME_WAIT`. Those rows are owned by the OS, usually PID 0, and can number in the thousands.
   - **Listening sockets** (TCP `LISTEN`, bound UDP): listed as "Listening" and not counted.
   - **UDP flows:** a flow is open while it has had traffic in the last **30 s**. After that it is closed.
   - **TCP flows:** a flow with traffic but no table row is closed **5 s** after its last packet.
   - **Closed rows:** greyed for 10 s and not counted.
   - **`ConnectionCounts.total`:** open TCP rows plus open UDP flows.
   - **`apps`:** the number of distinct apps among them.
4. **Which end is remote.**
   - The flow key is the local port plus the remote IP and port.
   - Expected for send events: `daddr`/`dport` is the remote end.
   - Receive events: pending. Implemented per the manifest meaning (`daddr`/`dport` = remote for all send and receive events), isolated in `remote_end` with synthetic test fixtures; to be confirmed on an elevated live capture (see Open items).
   - Inbound TCP and unconnected UDP use the same key. Each remote peer of a UDP socket is its own flow.
5. **Code placement.**
   - `sluice-core` gets a `ConnectionSource` trait: per-tick flows plus the table.
   - The Windows implementation goes in `sluice-capture-win`, alongside the existing ETW session.
   - The Linux crate gets a stub that returns nothing.
   - Per-app rates are untouched.
6. **"Open" column.** It shows the time since Sluice first saw the flow. Rows that were already open when the daemon started are marked "before start" in a tooltip.
7. **Per-host rollups.** Not in this build. Keeping the remote address per flow is the groundwork; rollups come with History (phase 3).
8. **Missing names.** A bare IP is accepted; there is no later lookup.
   - Names are matched by (PID, IP) first, so an app sees the name it asked for even on shared CDN IPs. Any-PID is the fallback.
   - A name stays while the IP has a live flow. Otherwise it is dropped after 24 h.
9. **Icons and names for idle apps.** Each `Connections` row carries the app id and name. The GUI requests icons for apps it hasn't seen yet. PID-to-app resolution keeps its existing cache.
10. **Small points.**
    - `100.64.0.0/10` (carrier-grade NAT, Tailscale) counts as **Local network**.
    - Grouped counts and sums cover the rows in the frame. A footer says "N more not shown" when the 2,000-row cap cut some.
    - When the cap is hit, rows drop in this order: closed rows first, then listening rows, then the idlest open rows.

## Open items (unverified live)

The session that built this was not elevated, so nothing below has been checked against a live ETW capture. Until it is, the behaviour rests on the provider manifest and synthetic test fixtures.

- (a) **Remote end and port byte order of receive events.** Compare the remote IP and port Sluice lists for a known connection (for example `curl` to a known host) with `netstat -ano`. Limiting and blocking (after v1) must not use the remote address until this is verified.
- (b) **DNS event 3008 version-0 layout and `QueryResults` format.** The layout was checked against this machine's provider manifest (`Get-WinEvent -ListProvider`), not a live captured event. Run `nslookup` while capturing and compare; the one-time "unexpected layout" warning logs the event version and user-data length for this.
- (c) **Idle RAM and CPU, and tick time,** with the real `WinAppResolver` and the real owner tables.
- (d) **Possible duplicate rows** if the PID in an ETW event differs from the PID in the owner table for the same connection.
- (e) **Two client-limit pipe tests** (`seventeenth_client_rejected`, `clients_that_never_read_do_not_lock_out_others`) skip when not elevated; run them elevated.
- (f) **WebView2 minimise or hide** actually stops the connection stream.
- (g) **Render performance** at 2,000 rows.

Privacy: the pipe grants read and write to Authenticated Users, so any local user can read per-process DNS host names and per-flow rates over it. Remote IPs, ports and PIDs are already visible to them via `netstat -ano`. No network egress is added.
