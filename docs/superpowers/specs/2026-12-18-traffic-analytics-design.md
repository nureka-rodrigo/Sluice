# Traffic analytics: design

Date: 2026-12-18. Status: approved by the user (plan approved after the brainstorm; choices below are theirs unless marked as my calls).
Parent spec: `2026-12-16-sluice-v1-design.md` §8.4, §10, §11 (Traffic analytics row). Builds on `2026-12-17-connections-design.md` (flows, host names) and `2026-12-18-history-design.md` (store, history IPC).

## Intent

Meet the bar of GlassWire's Traffic Monitor tab in Sluice's own look: a big graph of download and upload for a chosen window, usage lists for that window (Apps, Hosts, Traffic type), a WAN/LAN split, a time scrubber and filters. It answers "what used my connection, and who did it talk to" for any window from five minutes to the longest history.

Audience: standard PC users (§2).

## Goals

- **PR 1:** the daemon keeps traffic per app, remote host, traffic type and scope (Internet / Local / unclassified); History becomes the **Traffic** screen with a range picker (5 m, 1 h, 24 h, 7 d, 30 d, 1 y), the graph, window totals, Apps / Hosts / Traffic type lists with bars split into download and upload, and a bottom bar with WAN and LAN totals. CSV export for chart, apps, hosts and traffic types.
- **PR 2:** a time scrubber under the graph (a strip of the whole range with two handles) and filters: click rows in a list to toggle them, a chip bar with "Clear all"; graph, totals and all lists narrow together.
- Lists add up to the graph's totals for any window.

## Non-goals

- Countries and a map (need the opt-in offline GeoIP database, rule 3).
- Per-second graphs. The 5 m range uses five-second buckets (see "Smooth 5 m graph"). Longer ranges keep their buckets.
- Host detail for usage recorded before this ships.
- JSON export, CLI export, a Settings screen for retention.

## Anti-goals

- Breaking the footprint budget (<30 MB RAM, <1% CPU idle) or writing on the capture path.
- A list that disagrees with the graph it sits under.
- Wrong host or port data shown as fact (see the live-check gate).
- Faked data: with no data a part is empty, never invented.

## Constraints

- Local only. No network calls; host names come from the DNS events the daemon already reads.
- Remote end and port byte order of ETW receive events are unverified live (connections design, open item a). **The elevated live check gates PR 1's merge.**
- Request frames stay under `MAX_REQUEST_FRAME`; replies under `MAX_FRAME`.

## Approaches considered

**Retention of host and type detail** (user picked 1):
1. **Minute rows for 24 h, hourly for 31 d, daily for 730 d.** Any window from a few minutes to a day has exact lists; small database (a day of minute rows is about 70,000 at most).
2. Hourly and daily only. Smallest, but a five-minute window cannot have an accurate Hosts list.
3. Recent minutes only in the daemon's memory. Lost on restart; memory grows with traffic.
4. Minute rows for 31 days. Millions of rows and dozens of rows written every minute; risks the footprint budget.

**Screen** (user picked 1): History becomes Traffic, one screen. Alternatives: a second screen beside History (two overlapping screens), or on the Live dashboard (already full).

**Layout** (user picked 1): graph on top, lists below, one page, with a bottom bar. GlassWire hides the graph while showing lists; here both stay visible.

**Where the graph reads from** (my call): the new traffic tables only, so graph and lists share one source and cannot disagree. The existing per-app tables stay for the Live ranges and the month card.

## Design

### Store (`sluice-store`, schema v3)

- `hosts(id, name)` and `kinds(id, name)` dictionary tables.
- `traffic_minute`, `traffic_hour`, `traffic_day`, keyed `(bucket, app_id, host_id, kind_id, scope)`, with `up` and `down`. Minutes are UTC minute numbers, hours UTC hour numbers, days local date numbers (as `usage_day`).
- `add_traffic_batch(unix_secs, utc_offset_secs, rows)` upserts a closed minute into all three tiers in one transaction.
- `query_traffic` picks the tier from the window (minute rows while the window starts within the last 24 h, hourly within 31 d, else daily), raises the bucket to at least the tier's resolution, and returns dense buckets plus per-list totals (apps, hosts with their busiest app, kinds, scope totals). Each list applies every filter except its own dimension's. Lists are capped at 500 rows with the rest folded into "Other".
- `prune`: minute rows older than 25 h, hourly older than 31 d, daily older than 730 d; unused hosts and kinds removed.

### Daemon

- A per-minute `TrafficBuffer` filled from the tick's flow deltas: app (from the resolved PID), host (DNS name if known, else the canonical IP), traffic type (from protocol and the well-known port) and scope (`is_local_network`).
- **Lists add up:** per-app totals from the ETW accumulator stay the truth. Bytes an app moved that its flows did not account for (flow table full, untracked) are written as host "(not attributed)", type "Other", scope unclassified.
- At most 300 rows per minute; the rest fold into host "Other hosts". Written with the usage rows in the same minute flush; shutdown flushes the open minute.
- `History::traffic_query` runs on a blocking thread and reports errors without internals, like history queries.

### IPC (protocol 5, then 6 for `Recent`)

- `Request::Traffic { query }` → `Response::Traffic { reply }`.
- `TrafficQuery`: start, end, bucket_secs, utc_offset_secs, and a `TrafficFilter` (apps, hosts, kinds, scope), each list at most 32 entries.
- `TrafficReply`: the real `bucket_secs`, buckets, apps, hosts (with `top_app`), kinds, scope totals.
- The existing `History` request stays for the Live ranges and the month card.

### GUI

- Drawer entry **History → Traffic**; the view is `Traffic.tsx`. Search narrows the three lists.
- Graph (existing `ActivityChart`), range buttons, window totals, three lists (`UsageList`), bottom `SummaryBar` (download, upload, total; WAN and LAN bars each split download/upload).
- Demo mode gets made-up hosts and types.

### Scrubber and filters (PR 2)

- **Filters.** Clicking a row in Apps, Hosts or Traffic type, or the Internet or Local network bar, turns a filter on or off (a row is a toggle button, `aria-pressed`). Several rows of one list can be on; a scope replaces the other scope. Each active filter is a chip above the graph (`FilterBar`) that removes itself when pressed, with "Clear all". The filter goes in `TrafficQuery`, so the graph, totals, all three lists and the scope bars narrow together; each list ignores its own dimension's filter, so more of its rows can be added. The "Other" app row has no executable and cannot be picked. A list takes at most 32 entries, as the service does. Filters stay when the range changes.
- **Scrubber.** A strip under the graph draws the whole range as a small area and has two handles (`role="slider"`, 24 px hit area): drag them, or use the arrow keys (one bucket, Shift for ten), Home and End. Handles snap to the overview's bucket edges and stay two buckets apart. The graph, totals and lists follow the picked window, read by a second query at a resolution that fits its length (`windowBucket`, at most about 180 buckets); until it arrives the whole range stays up, dimmed. A drag asks the service once, on release.
- **Following now.** A window whose end handle sits at the right edge keeps following now instead of ending at the moment it was picked (`to: null`). A window covering the whole range is no selection. The overview slides on as time passes; a window it has slid past is dropped. Changing the range clears the window.
- **Cost.** While a window is picked the whole-range query is read every 10 s instead of 2 s, since it only backs the strip.
- **Exports** follow what is on screen, and a picked window is named `selection` in the file name.

### Smooth 5 m graph

- Approaches: (1) a RAM ring of totals only in the daemon (chosen), (2) the same ring with the full app, host and type rows so the lists match the graph exactly (more RAM and work per tick, pushes on the footprint budget), (3) the app's own once-a-second samples (no daemon work, but only data since the window was opened, and it disagrees with the lists more). Resolution 5 s (60 points for 5 minutes), chosen by the maintainer over 1 s and 10 s.
- `RecentRing` in the daemon (`recent.rs`) keeps total up and down per 5-second bucket for the last 360 s, in memory only and empty after a restart. It is filled in the tick next to the usage buffer, under the same `Recorder` lock, and costs a few kilobytes. `Request::Recent` / `Response::Recent` (protocol 6) return every bucket of the last 360 s up to the one filling, quiet ones as zeros, plus `from`, the time the service began to count: nothing is reported from before it, since that time was not watched.
- The 5 m graph draws the last 300 s of those buckets, on an axis that is always five minutes long. Right after a restart the left part is empty, as that time was not watched, and it fills in as the service runs. Because the ring has no app, host or type, the graph goes back to minute buckets once a filter is on or a window is picked on the scrubber. The totals above the graph, the lists and the scrubber strip still come from the minute rows, so for 5 m the totals can differ from the graph by up to a minute at the edges.
- A bucket still filling is averaged over the time elapsed in it, over at least half a bucket (2.5 s) for fine buckets and 10 s for minute buckets. The chart CSV export saves the buckets that are on screen.

### Real time

- The Traffic screen reads again every 2 seconds (one read at a time), and a still-filling bucket is averaged over the time that has passed in it.
- The minute in progress is not stored until it closes, but it is part of every traffic answer: the tick loop fills it under a lock shared with the queries (`Recorder` in the daemon), a query copies it out, and the store counts it in through the normal writer inside a transaction that is rolled back (`query_traffic_with_open`). Nothing partial is ever stored, and the open minute's unattributed bytes are worked out the same way as for a closed one.

### Traffic types

A table in `sluice-core` maps protocol and port to a short label (HTTPS, HTTP, QUIC, DNS, mDNS, SSDP, NTP, DHCP, SMB, RDP, SSH, and so on). The remote port is tried first, then the local port (inbound traffic); anything else is "Other".

## Left to the builder

- Exact label set, the cap on rows per minute, SQL layout, chart styling details.

## Open items

- Elevated live check (gate for PR 1; its result was not recorded here): `curl` a known host and compare the Hosts row and port with `netstat -ano`; `nslookup` to confirm names; restart the service and confirm history persists.
- No host detail for usage recorded before this ships.
- Countries and a map need the opt-in GeoIP database.
- Idle footprint, read on 2026-12-18 on the maintainer's dev machine after PR 1: `sluiced` 14.4 MB working set (4.4 MB private), 0.16% of one core over 10 s, 136 handles. The budget is under 30 MB and under 1%. The app window (the Tauri process plus its WebView2 processes) was reported at about 140 MB and 0.3% CPU at most.
- Not checked by eye: the scrubber and chips have not been seen on screen (no browser was available); only the pure logic, the markup contract and the contrast of the colours are tested.
