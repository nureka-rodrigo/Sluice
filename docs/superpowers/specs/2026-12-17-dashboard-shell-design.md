# Dashboard shell: design

Date: 2026-12-17. Status: approved by the user in conversation.
Parent spec: [`2026-12-16-sluice-v1-design.md`](2026-12-16-sluice-v1-design.md), §8.0 (target UI) and §8.3 (Material Design 3).
Visual target: [`docs/design/2026-12-17-dashboard-mockup.png`](../../design/2026-12-17-dashboard-mockup.png). The file now holds a screenshot of the app that replaced the original mockup on 2026-12-23.

## Intent

Turn the bare live table into the first version of the real Sluice app: the dashboard from the design, built only on data Sluice has today. It should look like the product a regular PC user would install, not a debug view.

## Goals

- **App shell:**
  - A navigation drawer with the logo, the **Live** and **Apps** destinations, the Support Sluice link at the bottom.
  - Below 900 px of window width, the drawer collapses to an icon rail.
  - A top app bar with the page title and a search field ("Search apps") that filters apps by name on both screens.
  - A **theme toggle** (sun/moon) in the top bar *(user request, 2026-12-17)*: it follows Windows until pressed, then remembers the choice in local storage. "Follow Windows" returns with Settings.
- **Live screen:**
  - **Stat cards:**
    - **Download** and **Upload**: the current rate, plus "Peak today N Mbps · HH:MM".
    - **Apps online**: the number of apps in the snapshot.
    - **Since sluiced started**: the session total of download plus upload, in bytes, with a ↓/↑ split.
  - **Network activity chart:** the last 10 minutes of total download, shown as a filled area, and upload, shown as a dashed line, on a shared Mbps axis, with a legend. Drawn with uPlot (already a dependency). The history lives in the GUI and starts empty when the window opens. *Expand* (user request, 2026-12-17): a button on the card opens the same live chart in a large dialog, about 90% of the window, closed by Esc, its close button or a click outside.
  - **Top apps card:** the 5 busiest apps, with icon or letter avatar, name, and ↓ and ↑ Mbps. It has a "See all apps" link that opens Apps.
- **Apps screen:** today's table (icon, name, ↓/↑ rates, total, 60 s sparkline), filtered by the search.
- **Units:** rates in bits per second (bps, Kbps, Mbps, Gbps; base 1000) in the GUI and in `sluice top`. Volumes stay in bytes.
- **Colour:** the M3 scheme is regenerated from seed **#0B57D0** (the design's blue) for light and dark. It still follows the Windows theme. The traffic roles `--sluice-down` and `--sluice-up` stay a colour-blind-safe blue/orange pair, at ≥4.5:1 on surfaces.
- **Daemon:** each snapshot gains:
  - `peak_today`: the highest total download rate and the highest total upload rate since local midnight, each with the `unix_ms` it happened.
  - `daemon`: sluiced's own memory (working set, bytes) and CPU (percent of the whole machine over the last tick).
  - `session_total`: bytes down and up across all apps since sluiced started. The "Since sluiced started" card cannot be summed from `apps`, because idle apps leave the snapshot after 10 s.

  `PROTOCOL_VERSION` goes to 2, so a mismatched app and daemon show the existing version banner.
- **Docs:** restore the two PR #10 commits that missed the merge: the icon decision, and the refined mockup image.

## Non-goals (hidden until their data exists, per §8.0)

The following stay out of this work, each waiting on the phase in brackets:

- Pause traffic, cap chips, Block switches and the Limited apps card (Limiting, after v1).
- The bell and recent alerts (phase 5).
- The range buttons other than Live, Used this month, and the History destination (phase 3).
- The Connections destination and card, and countries (connections view, GeoIP).
- Settings (nothing to set yet).
- A bytes-per-second option.

## Anti-goals

- Showing any card, control or number that is not backed by real data. Demo data appears only in a plain browser, labelled "demo data" as today.
- Breaking the footprint budget. The GUI's chart history is bounded at 600 samples, and the daemon's self-stats cost one cheap syscall pair per tick.
- New runtime dependencies.

## Constraints

- Everything from the parent spec and the live-per-app PRs still applies:
  - M3 tokens only, no hard-coded colours in components;
  - self-hosted fonts;
  - Sluice's own outline icons;
  - WCAG 2.1 AA, with `styles.test.ts` keeping the contrast checks;
  - keyboard focus rings and `prefers-reduced-motion`.
- The peak resets at local midnight and whenever sluiced restarts, because nothing is persisted until phase 3.
  - On Windows the daemon reads the local date through `GetLocalTime`.
  - On Linux (a stub for v1) it uses the UTC date.
- **Daemon self-stats on Windows:** `GetProcessMemoryInfo` gives the working set, and `GetProcessTimes` gives CPU as the delta of kernel plus user time over the wall-clock delta times the logical CPU count. Both go through windows-sys, which is already in the workspace; only feature flags are added. On Linux the self-stats are zero for now.
- Small downloads are fine by day (one-off palette generation only; no new dependency is added to the app).

## Approaches

1. **Signal-based screen switch in SolidJS plus uPlot (chosen).** One `view` signal picks Live or Apps. Components are split into files under `app/src/`. It needs no router dependency for two screens, and uPlot is already installed and named by the spec.
2. **`@solidjs/router`.** It gives proper URLs and history, but it is a new dependency with nothing to route to in a desktop window with two screens. Rejected.
3. **Chart in hand-drawn SVG, like the sparklines.** It is lighter, but redrawing an SVG path of 600 points every second is wasteful, and the spec names uPlot for charts. Rejected.

For the daemon data, the alternative of computing the peak in the GUI was rejected: it would reset whenever the window closes, and the spec puts it in the snapshot.

## Builder's calls

- Component and file split, the breakpoint details, and the exact copy of empty states:
  - Live with no traffic: the cards show 0 and the chart is flat.
  - Disconnected: the existing banner, with the cards and chart cleared.
- Letter-avatar colours, as long as they come from M3 container roles.
- How peak and self-stats are tested. They must be unit-tested with injected clocks and dates, not real time.

## User revisions (2026-12-17, during build)

- The "Local only" trust card is removed. The snapshot still carries the daemon's own stats, which the GUI does not show for now.
- The drawer is collapsible. Collapsed, it is an icon rail (menu button and nav icons), and the state is remembered. The logo hides when collapsed, because it would otherwise move (user, 2026-12-17; this replaces the earlier "logo mark without the text").
- The chart's y-axis adapts to the traffic: the top is a nice value just above the busiest point, with 4–6 gridlines and one unit per axis.
- The theme toggle sits at the far right of the top bar.
- **Pause traffic is dropped** from the target UI and is not planned.
