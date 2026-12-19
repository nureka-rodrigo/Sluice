# History: design

Date: 2026-12-18. Status: approved by the user ("do phase 3 History" through to the PR, defaults as stated in the brainstorm message: 31 days of per-minute detail, 2 years of daily totals, local-date days).
Parent spec: `2026-12-16-sluice-v1-design.md` §8.0, §8.1 (History), §10, §11 (phase 3).

## Intent

Keep what each app moved, on disk, so the user can answer "how much did I use, and which app" without keeping the window open. The dashboard stops hiding its longer ranges and gets its "Used this month" card; the drawer gets a History screen.

Audience: standard PC users (§2).

## Goals

- `sluiced` records per-app upload and download bytes per minute to a local SQLite database, with per-day totals.
- Data survives a restart of the service and of the PC.
- The Live chart gets range buttons **Live · 1 h · 24 h · 7 d**; the other three read history.
- The dashboard shows **Used this month** (total, download/upload split) when history is available.
- A **History** screen: range picker (24 h, 7 d, 30 d, 1 y), a totals chart, a per-app usage list that adds up to the chart, a click on an app narrows the chart to it, and an **Export CSV** button.
- Retention: per-minute rows 31 days, per-day rows 730 days; pruned at start and then hourly.

## Non-goals (this build)

- Per-host, traffic-type and WAN/LAN rollups, the time scrubber and filters (Traffic analytics, §8.4).
- JSON export and `sluice` CLI export (the screen exports CSV only).
- A Settings screen for retention (the constants are in `sluice-store`).
- Tightening the database's ACL (the installer phase sets up the data folder).
- Linux data folder polish (`/var/lib/sluice` is used; Linux is a stub).

## Anti-goals

- Writes every second, or any write on the capture path.
- Breaking the footprint budget (<30 MB RAM, <1% CPU idle).
- A history number that disagrees with the chart it sits beside.
- Faked history: with no data the parts are hidden or empty, never invented.

## Approaches considered

**Where the minute totals come from** (picked 1):
1. **Accumulate in the daemon's tick loop.** Each tick already walks the per-process byte deltas; add them into a per-app buffer and write it once a minute. No new capture work, one transaction a minute.
2. Read `AppTable` totals each minute and diff them. Apps leave the table after 10 s idle, so a diff loses bytes.
3. Write every tick. Simple, but 60x the writes for no gain.

**Day buckets** (picked 1): the existing schema keys days by UTC. "Since Dec 1" and daily bars would then be off by the user's UTC offset.
1. **Key days by local date, using the offset at write time**; the store takes the offset as an argument, the daemon reads it from the OS. Queries take the client's offset.
2. Keep UTC days and fix it up in the GUI. Cannot be fixed for a total that spans days.
3. Drop `usage_day` and sum minutes. Cannot reach 2 years.

**How the GUI reads history** (picked 1): a one-shot request/response on its own connection (`Request::History`), not a subscription. History does not change second by second, and a subscription would hold a client slot for nothing.

## Design

### Store (`sluice-store`, schema v2)

- `usage_minute(app_id, minute, up, down)` as now (UTC minute number: a minute is the same everywhere).
- `usage_day(app_id, day, up, down)`: `day` is a **local** date number (`(unix_secs + utc_offset) / 86400`). Nothing wrote schema v1, so v2 changes the meaning with no migration.
- `add_usage_batch(unix_secs, utc_offset_secs, rows)`: one transaction; each row is an app path, a display name and up/down bytes. The name is kept up to date on the `apps` row.
- `query(&Query) -> Usage`: `start`, `end` (unix seconds), `bucket_secs`, `utc_offset_secs`, optional app path. `bucket_secs` below 86,400 reads minutes (a multiple of 60); a multiple of 86,400 reads days. Returns **dense** buckets (zeros included; at most 2,000) and per-app totals for the whole range, busiest first (at most 500; the rest are folded into one "Other" row, so the list always adds up to the buckets when no app filter is set).
- `prune(now_secs, utc_offset_secs)`: deletes minutes older than 31 days and days older than 730 days.

### Daemon (`sluiced`)

- `history.rs`: `UsageBuffer` (per-app up/down bytes for the open minute; pure, tested) and `History`, a handle on `Arc<Mutex<Store>>` whose work runs in `spawn_blocking`.
- The tick loop adds each delta to the buffer; when the minute number changes, the closed minute is flushed. On Ctrl+C the open minute is flushed before exit.
- Data folder: `%ProgramData%\Sluice\history.db`; `SLUICE_DATA_DIR` overrides it (tests, portable use). If the database cannot be opened (or is from a newer build), the daemon logs a warning and runs **without history**; history requests then get an error and everything else works.
- Local offset: Windows `GetTimeZoneInformation`; elsewhere 0.

### IPC (protocol 4)

- `Request::History { query: HistoryQuery }` → `Response::History { reply: HistoryReply }`.
- `HistoryQuery { start, end, bucket_secs, utc_offset_secs, app: Option<AppId> }`; the daemon validates: `end > start`, span ≤ 2 years, bucket is a multiple of 60 and, past a day, of 86,400, at most 2,000 buckets, offset within ±18 h. A bad query gets `Error`, never a panic or a huge allocation.
- `HistoryReply { buckets: Vec<HistoryBucket { start, up, down }>, apps: Vec<HistoryApp { app, name, up, down }> }`. `start` is unix seconds (a day bucket's local midnight).
- The client crate gets `query_history(query)`.

### GUI

- Tauri command `history_query(query)` returns the reply or an error string.
- Pure module `historyData.ts` (tested): range presets and their bucket sizes, the request for a range, bucket averages in bits/s, month-to-date totals, CSV text.
- `ActivityChart` takes an optional fixed window and a time-label format, so it can draw 1 h / 24 h / 7 d as well as live.
- Live: range buttons on the chart card; the 4th stat card shows **Used this month** when history answers, else "Since sluiced started" as before.
- History screen (drawer entry after Connections).
- Demo mode (plain browser) gets made-up history so the screens can be looked at.

### Range presets

| Range | Window | Bucket | Source |
|---|---|---|---|
| 1 h | last 60 min | 1 min | minutes |
| 24 h | last 24 h | 5 min | minutes |
| 7 d | last 7 days | 30 min | minutes |
| 30 d (History) | last 30 days | 1 day | days |
| 1 y (History) | last 365 days | 1 day | days |
| Month (card) | local 1st of month → now | 1 day | days |

## Constraints

- Daemon footprint holds: one small map, one write a minute.
- Local only; no network calls.
- IPC requests stay under `MAX_REQUEST_FRAME`; replies under `MAX_FRAME` (500 app rows plus 2,000 buckets is far below it).

## Left to the builder (my calls)

- Retention constants (31 d / 730 d), "Other" folding at 500 apps, the preset buckets above.
- CSV: the History screen has two export buttons. One saves the chart's buckets (`start,down_bytes,up_bytes`, start as local ISO time); the other saves the per-app totals (`app,name,down_bytes,up_bytes`). Bytes, not bits, so the file adds up exactly.
- Month card uses local calendar month (the quota reset day arrives with quotas, v1.x).

## Open items

- Elevated live check of history across a service restart: done on 2026-12-19. History showed the earlier days after a reboot, with the daemon running as the service.
- Database ACL and data-folder setup: done by the daemon at every start and by `sluiced install` (service plumbing design). The installer only has to call `sluiced install`.
