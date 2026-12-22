# Awareness design (phase A)

Date: 2026-12-22. Refines phase A in section 11 of `2026-12-16-sluice-v1-design.md`.

"User decision" marks what the user chose. Everything else is a proposal from the design and may be changed.

## 1. Intent

Sluice answers "what is using my connection" only while its window is open. Awareness lets it tell the user things on its own: how close they are to their data allowance, that a new program went online, or that something is uploading far more than usual.

It comes after Limiting (phase 4) and before the other v1.x groups *(user decision, 2026-12-22)*.

**Goals:** a tray presence, a data plan with warnings and a forecast, two alerts, a weekly summary.

**Non-goals:** per-app quotas and automatic caps (phase B), asking before an app connects (phase B), countries and ping (phase C), devices and system-change alerts (phase D), a download spike alert.

**Anti-goals:** a heavy background process, a stream of notifications the user learns to ignore, anything that leaves the machine.

## 2. Constraints

- Closing the window today ends the program. Nothing else runs in the user's session, and a Windows service cannot show notifications there.
- The service sees traffic even before anyone signs in, so it is the part that detects alerts.
- Tauri's notification plugin has no action buttons on desktop. A notification only informs, and actions live in the app.
- The window still destroys its web view when closed (v1 design, section 8.2).

## 3. Approaches

| Way | Trade-off |
|---|---|
| **Tray inside the current app** | One program that reuses the service connection code. Uses more memory than a tiny program |
| Separate tiny tray program | Lightest, but a second thing to build, install and update |
| The service starts a notifier per alert | Nothing stays running, but there is no live graph, and launching into the user's session from a LocalSystem service is fragile and risky |

Chosen: the tray inside the current app *(user decision, 2026-12-22)*.

**Gate:** with no window open, the app holds under 20 MB of private memory and under 0.5% CPU, with no WebView2 processes left. Measured before PR A1 merges. If it misses, switch to the separate program.

## 4. PR A1: tray

**Behaviour**
- Closing the window leaves Sluice in the tray. **Keep running in the tray when closed** is a Settings switch, on by default. Turned off, closing quits as it does today, and there are no notifications. Settings says so.
- Tray tooltip: current download and upload rates, in the chosen speed unit. When the service is not reachable it says so.
- Tray menu: **Open Sluice** and **Quit**. Quit ends the program. The service keeps running.
- The icon becomes a small graph of the last minute.
- A left click opens a quick popup: rates, the top three apps, the data plan once A2 exists, and **Open Sluice**. It closes, and destroys its web view, when it loses focus. The memory gate is measured with it closed.
- Opening Sluice a second time brings up the running one.
- **Open Sluice when I sign in** starts in the tray with no window while the tray switch is on.
- The check for updates at opening runs at most once per program start, not every time the window is rebuilt.

**Build notes**
- Enable Tauri's `tray-icon` feature. On `RunEvent::ExitRequested`, call `prevent_exit()` while the switch is on, except for Quit.
- A closed window is destroyed. Reopening builds it from the window config and reuses the show-after-first-paint and `SHOW_FALLBACK` logic in `app/src-tauri/src/main.rs`.
- Stop `ConnectionsTask` (`daemon.rs`) when the window is destroyed.
- `tauri-plugin-single-instance`, registered before other plugins.
- The snapshot subscription in `daemon.rs` feeds the tooltip and icon. It holds one of the service's 16 client slots for as long as the tray runs.
- Settings the Rust side needs without a window live in a JSON file in the app's config folder, not in web storage.
- `autostart.rs` adds `--tray` to the Run value, and `is_on` accepts it. Update `STARTUP_NOTE` in `app/src/settings.ts` and the "closes completely" line in `README.md`.
- The installer must upgrade and uninstall while the tray is running.

## 5. PR A2: data plan

**Behaviour**
- Off by default. Settings: allowance, reset day of the month, reset hour.
- A reset day the month does not have (29 to 31) falls on its last day. Times are local.
- Notifications at 50%, 80% and 100%, each once per cycle.
- Counts internet and unclassified bytes, not local network traffic.
- Forecast: average daily use so far in the cycle (counting at least one day), projected to the reset. When that passes the allowance, say on which date it runs out.
- With the plan on, the "Used this month" card follows the cycle and shows exactly the counted bytes, split into download and upload, and says it is internet use. With the plan off it stays as today, local network traffic included.

**Build notes**
- Computed in the app's Rust side. The service already keeps the history, so there is no protocol change.
- Use `Request::Traffic` from the cycle start to now and read `scopes`. Ask for hourly buckets (`bucket_secs` 3600): a bucket of a day or more reads the daily tier, which drops the reset hour. Hourly data is kept 31 days. A 31-day cycle with a clock change that repeats an hour is one hour longer than that, so never ask for a start more than 31 days back: in that last hour the count misses the first hour of the cycle. Test it.
- Stored hours are UTC. In half-hour and 45-minute time zones the cycle start rounds down to a UTC hour, so up to 45 minutes of the previous cycle may be counted.

## 6. PR A3: alerts and weekly summary

**Alerts**
- **New app online:** an app's first internet traffic. Not for "System" or "Unknown". Silent for 24 hours after a fresh install. On upgrade, apps already in the traffic history with internet traffic count as known. A new version folder of the same program is the same app: compare paths with version-number folders such as `app-1.2.3` ignored.
- **Unusual upload:** in the last 10 minutes an app sent at least 100 MB to the internet, and at least 5 times its average per active hour over the last 14 days. No alert for an app with no earlier history. At most one per app per day. Both numbers are starting values.
- Each type has its own notification switch, on by default.
- A bell and a **Recent alerts** card list them (v1 design, section 8.0), with **Ignore**, **Clear all** and, because Limiting ships first, **Block**.
- **Ignore** dismisses that one alert. An unusual-upload alert also offers **Don't warn about this app**, so a backup or sync app can be silenced. Settings lists the silenced apps and can undo it.
- When the tray starts, only alerts from the last 10 minutes notify. Older ones wait in the list.

**Weekly summary:** once a week, the first time the tray runs on or after Monday: last week's internet download and upload totals and the three apps that used the most. It leaves out local network traffic, like the data plan. Has its own switch.

Alert and notification text follows the UI rule: no semicolons.

**Build notes**
- The service detects and stores alerts in a new `alerts` table (the next store schema version), bounded and pruned.
- A new IPC request returns alerts after a given id, bounded per reply, in the next protocol version.
- What a user has seen, cleared or silenced is kept per user, in the app.
- **Block** calls whatever Limiting provides. Nothing blocks today.
- Detection must keep the service within its budget: under 30 MB of memory and 1% CPU.

## 7. Testing

- Unit tests: cycle boundaries (short months, daylight saving), forecast, warning-once, both alert rules, version-folder matching.
- By hand, for the tray: close and check Task Manager for WebView2 processes and memory, reopen, start twice, sign out and in, upgrade and uninstall with the tray running, portable ZIP.
- By hand, for alerts: a small allowance, a program new to the machine, a large upload.

## 8. To verify while building

- Whether notifications show Sluice's name and icon from the portable ZIP, or only from the installed app.
