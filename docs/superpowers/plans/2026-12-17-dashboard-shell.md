# Dashboard Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the live table into the dashboard from the design: a drawer, a top bar with search, and Live and Apps screens, with Mbps units, a blue M3 theme, and peak-today, session-total and daemon self-stats in the snapshot.

**Architecture:**
- The daemon adds three fields to `Snapshot`, and `PROTOCOL_VERSION` goes to 2:
  - `peak_today`, from a pure tracker keyed by local date;
  - `session_total`, from the rate engine's totals;
  - `daemon`, from a CPU sampler over the process's own times.
- The GUI keeps its Tauri event plumbing in a `store.ts` module. Pure, tested helpers (`filter.ts`, `series.ts`, `format.ts`) feed SolidJS views.
- One `view` signal switches between Live and Apps. The activity chart uses uPlot, which is already a dependency.

**Tech Stack:** Rust (workspace MSRV 1.89, windows-sys 0.61), Tauri 2, SolidJS, TypeScript, uPlot, `node --test`.

**Spec:** `docs/superpowers/specs/2026-12-17-dashboard-shell-design.md`. Its parent is `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` §8.0 and §8.3. The visual target is `docs/design/2026-12-17-dashboard-mockup.png`.

## Global Constraints

- No new runtime dependency, in the app or in any crate.
  - windows-sys feature flags may be added.
  - A one-off palette script may use `@material/material-color-utilities` via `npx` from the scratchpad; it is never added to `package.json`.
- Show nothing that real data does not back. These stay out:
  - Pause traffic, cap chips, Block switches, Limited apps;
  - the bell and alerts;
  - range buttons other than Live, Used this month, History;
  - Connections, countries, Settings.
- Rates are shown in bits per second, base 1000, with units `bps`, `Kbps`, `Mbps`, `Gbps`, `Tbps`. Volumes stay in bytes (`B`, `KB`, `MB`, `GB`, `TB`).
- The number rule is shared by Rust and TS: 0 decimals when the unit is the smallest one or the value is ≥ 100, otherwise 1 decimal.
- Colours come only from M3 tokens (`--md-sys-color-*`) and the traffic roles `--sluice-down` (blue) and `--sluice-up` (orange). Text roles reach ≥ 4.5:1 on surfaces in both schemes, and `app/src/styles.test.ts` must keep passing.
- The M3 seed colour is `#0B57D0`. The theme follows Windows (`prefers-color-scheme`) until the user presses the theme toggle (Task 7), which saves the choice. Dark tokens sit on `:root`, and light tokens on `:root[data-theme="light"]`.
- Icons come only from `app/src/icons.tsx`: 24 px grid, 2 px round strokes, `currentColor`. Add any new glyph there in the same style. Fonts stay self-hosted.
- Every interactive element keeps a visible focus ring. Motion respects `prefers-reduced-motion`.
- The GUI keeps at most 600 chart samples, 10 minutes at 1 per second. The daemon's self-stats cost one `GetProcessMemoryInfo` and one `GetProcessTimes` call per tick.
- Commits:
  - Conventional Commits, no AI attribution lines.
  - Never push to `main`.
  - `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `pnpm --dir app build && pnpm --dir app test` must pass before each commit.

## Review Focus

1. **The day rolls over at local midnight while sluiced runs.** The peak must reset to the first tick of the new day, not carry yesterday's value (Task 2 test `new_day_resets_peak`).
2. **A narrow window.** At 640 px wide the drawer becomes an icon rail, with no horizontal page scroll and every destination still reachable by keyboard (Task 6 CSS contract test `rail_below_900px`).
3. **The daemon disconnects.** The stat cards, chart series, top apps and trust-card stats clear; nothing stale stays on screen (Task 6 store test `disconnect_clears_series`).
4. **A search matches nothing.** Both screens show "No apps match “<query>”" instead of an empty card. A query of only spaces counts as empty (Task 6 `filterApps` tests).
5. **Extreme rates.** 0 renders "0 bps"; ≥ 1 Gbps renders in Gbps; and `u64::MAX` bytes per second does not overflow in Rust (Task 4 format tests).

---

### Task 1: Snapshot v2 types

**Files:**
- Modify: `crates/sluice-ipc/src/lib.rs`, `crates/sluice-ipc/src/client.rs` (test helper), `crates/sluice-daemon/src/apps.rs`, `crates/sluice-daemon/src/main.rs`, `crates/sluice-daemon/src/server.rs` (test helpers), `crates/sluice-cli/src/top.rs` (test helper)
- Modify: `app/src/types.ts`, `app/src/demo.ts`

**Interfaces:**
- Produces (Rust, `sluice_ipc`):
  ```rust
  pub const PROTOCOL_VERSION: u32 = 2;
  #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
  pub struct Peak { pub bps: u64, pub unix_ms: u64 }          // unix_ms 0 = no peak yet
  #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
  pub struct PeakToday { pub down: Peak, pub up: Peak }
  #[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
  pub struct DaemonStats { pub mem_bytes: u64, pub cpu_pct: f32 }
  // Snapshot gains: pub peak_today: PeakToday, pub session_total: Counter, pub daemon: DaemonStats
  ```
  `Snapshot` derives `Default`. `AppTable::tick` fills `session_total` from a new `AppTable::session_total(&self) -> Counter`, the saturating sum of every engine total. It leaves `peak_today` and `daemon` at their defaults; Task 3 fills them.
- Produces (TS, `types.ts`): `Peak`, `PeakToday`, `DaemonStats` mirroring the Rust types with snake_case fields. `Snapshot` gains `peak_today`, `session_total: Counter` and `daemon`.

- [ ] **Step 1: Write the failing tests**
  - In `sluice-ipc`: `snapshot_v2_round_trips` encodes and decodes a `Snapshot` with every new field non-zero and asserts equality, and asserts that the JSON has the keys `peak_today`, `session_total` and `daemon`.
  - In `apps.rs`: `session_total_survives_idle_apps` records 1000 bytes down for app A, ticks past `ACTIVE_WINDOW` so A leaves `apps`, and asserts `snap.apps.is_empty()` and `snap.session_total == Counter { up: 0, down: 1000 }`.
- [ ] **Step 2:** Run `cargo test -p sluice-ipc -p sluice-daemon`. Expected: a compile FAIL on the missing fields.
- [ ] **Step 3:** Add the types, `Default`, `session_total()`, and the version bump.
  - Fix every `Snapshot { .. }` literal with `..Default::default()`.
  - Check that the snapshot frame budget in `apps.rs` (`trim`) still holds with the extra fields. Adjust its fixed overhead constant if it has one.
  - In `types.ts` and `demo.ts`, the demo fills `session_total` from its running totals, `peak_today` from the highest summed rates seen with `Date.now()`, and `daemon` as `{ mem_bytes: 24e6, cpu_pct: 0.4 }`.
- [ ] **Step 4:** Run the full gate from the Global Constraints. Expected: PASS.
- [ ] **Step 5:** Commit `feat(ipc): snapshot v2 with peak, session total and daemon stats`.

### Task 2: Peak-today tracker

**Files:**
- Create: `crates/sluice-daemon/src/peak.rs`
- Modify: `crates/sluice-daemon/src/main.rs` (`mod peak;`, with the R9-style `#[allow(dead_code)] // wired in Task 3` on the mod line), `crates/sluice-daemon/Cargo.toml` (windows-sys with `Win32_Foundation` and `Win32_System_SystemInformation`)

**Interfaces:**
- Produces:
  ```rust
  /// Opaque local calendar day: y*10000 + m*100 + d on Windows (local time), days since the Unix epoch (UTC) elsewhere.
  pub type Day = u32;
  pub fn today(unix_ms: u64) -> Day;          // Windows: GetLocalTime (unix_ms unused); else unix_ms / 86_400_000
  #[derive(Default)] pub struct PeakTracker { /* day: Option<Day>, peak: PeakToday */ }
  impl PeakTracker { pub fn update(&mut self, day: Day, down_bps: u64, up_bps: u64, unix_ms: u64) -> PeakToday; }
  ```
  Each direction keeps its own maximum. A strictly higher rate replaces the peak and its time. An equal rate keeps the earlier time. A zero rate never sets a peak, so `unix_ms` stays 0 until the first real traffic.

- [ ] **Step 1: Write the failing tests** in `peak.rs`:
  - `first_traffic_sets_peak`: `update(1, 100, 50, 10)` → down `{100,10}`, up `{50,10}`.
  - `lower_rate_keeps_peak`: then `update(1, 90, 40, 20)` → unchanged.
  - `higher_rate_replaces_and_directions_are_independent`: then `update(1, 200, 10, 30)` → down `{200,30}`, up `{50,10}`.
  - `equal_rate_keeps_earlier_time`: then `update(1, 200, 50, 40)` → down `{200,30}`, up `{50,10}`.
  - `zero_traffic_has_no_peak`: a fresh tracker with `update(1, 0, 0, 5)` → `PeakToday::default()`.
  - `new_day_resets_peak`: after the above, `update(2, 5, 1, 50)` → down `{5,50}`, up `{1,50}`.
  - `today_is_stable_within_a_call_pair`: `today(x) == today(x)` for a fixed `x`. On non-Windows, also `today(86_400_000 * 3 + 1) == 3`.
- [ ] **Step 2:** Run `cargo test -p sluice-daemon peak`. Expected: FAIL.
- [ ] **Step 3:** Implement. The Windows `today` is a thin, commented `unsafe` call to `GetLocalTime`.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): track today's peak rates`.

### Task 3: Daemon self-stats and wiring

**Files:**
- Create: `crates/sluice-daemon/src/selfstats.rs`
- Modify: `crates/sluice-daemon/src/main.rs` (wire peak and self-stats into the tick; remove Task 2's `allow`), `crates/sluice-daemon/Cargo.toml` (add `Win32_System_ProcessStatus` and `Win32_System_Threading`)

**Interfaces:**
- Consumes: `PeakTracker`, `today` (Task 2); `DaemonStats`, `Snapshot` fields (Task 1).
- Produces:
  ```rust
  pub fn cpu_pct(cpu_delta: Duration, wall_delta: Duration, cpus: u32) -> f32; // 100 * cpu / (wall * cpus), clamped to 0.0..=100.0; 0.0 when wall or cpus is 0
  pub struct SelfStats { /* last: Option<(Duration, Instant)>, cpus: u32 */ }
  impl SelfStats {
      pub fn new() -> Self;                         // cpus = available_parallelism, min 1
      pub fn sample(&mut self, now: Instant) -> DaemonStats; // first call: cpu_pct 0.0; None from the OS → DaemonStats::default()
  }
  fn read_process() -> Option<(u64, Duration)>;     // (working set bytes, kernel+user time); None on non-Windows
  ```
  In the tick, after `table.tick(..)`:
  - `snapshot.peak_today = tracker.update(peak::today(ms), sum_down, sum_up, ms)`, where the sums are the saturating sums of `snapshot.apps` rates;
  - `snapshot.daemon = stats.sample(now)`.

- [ ] **Step 1: Write the failing tests:**
  - `cpu_pct(1s, 1s, 1) == 100.0`; `cpu_pct(500ms, 1s, 4) == 12.5`; `cpu_pct(0, 1s, 8) == 0.0`; `cpu_pct(1s, 0, 8) == 0.0`; `cpu_pct(3s, 1s, 2) == 100.0` (clamped).
  - `#[cfg(windows)] read_process_reports_this_process`: `mem > 1_000_000` and the CPU time is non-zero after a short busy loop.
  - `first_sample_has_zero_cpu`: `SelfStats::new().sample(Instant::now()).cpu_pct == 0.0`.
- [ ] **Step 2:** Run `cargo test -p sluice-daemon selfstats`. Expected: FAIL.
- [ ] **Step 3:** Implement. The Windows calls are thin, commented `unsafe` wrappers on `GetCurrentProcess`: `GetProcessMemoryInfo` gives `WorkingSetSize`, and `GetProcessTimes` gives kernel + user `FILETIME` in 100 ns units. Wire both into `main.rs`.
- [ ] **Step 4:** Run the gate, then run `sluiced` elevated for 5 s with `sluice top --json` (or a debug log) and check that `daemon.mem_bytes > 0`. Expected: PASS.
- [ ] **Step 5:** Commit `feat(daemon): report own memory and CPU, fill today's peak`.

### Task 4: Rates in bits (CLI and GUI)

**Files:**
- Modify: `crates/sluice-cli/src/top.rs`, `app/src/format.ts`
- Create: `app/src/format.test.ts`

**Interfaces:**
- Produces:
  - Rust: `pub fn format_rate(bytes_per_sec: u64) -> String`, now in bits. Compute the bits in `f64` so that `u64::MAX` cannot overflow.
  - TS: `export function formatRate(bytesPerSec: number): string`, now in bits; `export function formatClock(unixMs: number): string`, local `HH:MM` with 24-hour, zero-padded; `export function formatPct(pct: number): string`, one decimal plus `%`.
  - Both languages share the vectors below.

- [ ] **Step 1: Write the failing tests.** These vectors are identical in Rust (`format_rate_bits`) and TS (`format.test.ts`):
  `0→"0 bps"`, `124→"992 bps"`, `125→"1.0 Kbps"`, `12_400→"99.2 Kbps"`, `12_500→"100 Kbps"`, `1_550_000→"12.4 Mbps"`, `125_000_000→"1.0 Gbps"`. Rust only: `u64::MAX→"147573953 Tbps"`.
  TS also checks:
  - `formatClock(new Date(2026, 11, 17, 9, 5).getTime()) === "09:05"`;
  - `formatPct(0.4) === "0.4%"` and `formatPct(12) === "12.0%"`;
  - that `formatBytes` is unchanged (`1000→"1.0 KB"`).
  Update `render_golden` in `top.rs`. The rows become: firefox `99.2 Mbps` down and `2.4 Mbps` up; Discord `40.0 Kbps` down and `9.6 Kbps` up. The header becomes `2 apps  ↓ 99.2 Mbps  ↑ 2.4 Mbps`. Totals stay in bytes. Keep the column widths if every value fits; otherwise widen and update `MIN_WIDTH`.
- [ ] **Step 2:** Run `cargo test -p sluice-cli` and `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3:** Implement. Both languages share one unit table and the rounding rule from the Global Constraints.
- [ ] **Step 4:** Run the gate. Expected: PASS.
- [ ] **Step 5:** Commit `feat: show rates in bits per second`.

### Task 5: Blue M3 theme

**Files:**
- Modify: `app/src/theme.css`, `app/src/styles.test.ts` (only if a test hard-codes a teal value)

**Interfaces:**
- Produces the same token names as today, with the values regenerated from seed `#0B57D0`.

- [ ] **Step 1:** In the scratchpad, generate the M3 light and dark schemes from `#0B57D0` with `npx -p @material/material-color-utilities` (`themeFromSourceColor`). Map every `--md-sys-color-*` already present in `theme.css` to its scheme role. Surface-container roles come from the neutral palette tones M3 defines:
  - dark: 4, 10, 12, 17, 22, 24;
  - light: 100, 96, 94, 92, 90, 87.
- [ ] **Step 2:** Replace the values.
  - Update the header comment: seed `#0B57D0`, "the design's blue", and the contrast figures for `--sluice-down` and `--sluice-up` on the new `surface`.
  - Retune those two only if a ratio falls below 4.5:1. They stay visibly blue and orange.
- [ ] **Step 3:** Run `pnpm --dir app test`. Expected: all contrast tests PASS.
- [ ] **Step 4:** Commit `feat(app): blue Material 3 theme from the design`.

### Task 6: App shell, store, search and Apps screen

**Files:**
- Create: `app/src/store.ts`, `app/src/filter.ts`, `app/src/filter.test.ts`, `app/src/store.test.ts`, `app/src/Shell.tsx`, `app/src/views/Apps.tsx`
- Modify: `app/src/App.tsx` (shrinks to the composition root), `app/src/styles.css`, `app/src/styles.test.ts`, `app/src/icons.tsx` (add `LiveIcon` and `SearchIcon`, from the design)

**Interfaces:**
- Consumes: `formatRate` and `formatPct` (Task 4); `Snapshot` v2 (Task 1).
- Produces:
  ```ts
  // filter.ts
  export function filterApps(apps: AppStat[], query: string): AppStat[]; // trimmed, case-insensitive substring of name OR app path; "" → apps unchanged
  // store.ts — pure reducer, so it is testable without Tauri
  export interface Series { t: number[]; down: number[]; up: number[] } // t in seconds, values in bits/s, ≤ SERIES_LEN
  export const SERIES_LEN = 600;
  export interface State { snap: Snapshot; status: DaemonStatus | null; series: Series; spark: Map<string, number[]> }
  export function onSnapshot(s: State, snap: Snapshot): State;          // pushes summed rates ×8 at snap.unix_ms/1000, trims to SERIES_LEN, updates spark via pushSnapshot
  export function onStatus(s: State, status: DaemonStatus): State;      // not connected → EMPTY snapshot, empty series and spark
  export const EMPTY: Snapshot;
  export type View = "live" | "apps";
  ```
  `Shell.tsx` renders the following; `App.tsx` owns the `view` and `query` signals and the Tauri listeners, which move out of today's `App.tsx` unchanged:
  - **Drawer:**
    - `LogoIcon` and "Sluice";
    - nav buttons Live and Apps, with `aria-current="page"` on the active one;
    - a spacer;
    - the trust card: shield icon, "Local only", "No telemetry, no account.", and a mono line `sluiced  <formatBytes(mem)> · <formatPct(cpu)> CPU`, shown only while connected;
    - the Support Sluice link.
  - **Top bar:** the `<h1>` title ("Dashboard" for Live, "Apps" for Apps), a search `<input type="search">` with `aria-label="Search apps"` and placeholder "Search apps", and the "demo data" chip when not in Tauri.
  - The service banner sits under the top bar, as today.
  - **Apps screen:** today's table, moved unchanged, filtered by `filterApps`.

- [ ] **Step 1: Write the failing tests:**
  - **`filterApps`:**
    - `"chr"` matches Chrome;
    - `"STEAM"` matches Steam;
    - `"  "` → all;
    - a path fragment `"riot games"` matches VALORANT;
    - `"zzz"` → `[]`.
  - **Store:**
    - `onSnapshot` appends a point with `down = sum(down_bps) * 8`;
    - after 601 snapshots, `series.t.length === 600` and the first value is dropped;
    - `disconnect_clears_series`: `onStatus(state, {state:"not_running"})` → `snap === EMPTY` and the series is empty.
  - **CSS contract in `styles.test.ts`:**
    - `rail_below_900px`: an `@media (max-width: 899px)` rule hides the `.drawer__label` text and sets the `.drawer` width to 80px;
    - `.nav-item:focus-visible` has an `outline`.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement.** Layout from the design:
  - **Shell:** a flex row with the drawer at 256 px (surface), and content that flexes on a `surface-container-low` background with 16 px gaps.
  - **Nav items:** 56 px tall, pill-shaped. The active item uses `secondary-container` and `on-secondary-container`.
  - **Search field:** a 48 px `surface-container-high` pill.
  - **No match:** each screen's empty state reads `No apps match “<query>”`.
  - **Narrow windows:** below 900 px the drawer becomes an 80 px rail with icons only. The labels stay as `aria-label`s on the nav buttons.
- [ ] **Step 4:** Run the gate, then check in a browser with `pnpm --dir app dev`:
  - the demo data shows;
  - search filters;
  - Live/Apps switches;
  - at 640 px the rail shows with no horizontal scroll.
- [ ] **Step 5:** Commit `feat(app): dashboard shell with drawer, search and Apps screen`.

### Task 7: Dark/light theme toggle *(user request, 2026-12-17)*

**Files:**
- Create: `app/src/theme.ts`, `app/src/theme.test.ts`
- Modify: `app/src/theme.css`, `app/src/styles.test.ts`, `app/src/index.tsx`, `app/src/Shell.tsx`, `app/src/icons.tsx` (add `SunIcon` and `MoonIcon`, in the same style), `app/src/styles.css`

**Interfaces:**
- Produces:
  ```ts
  // theme.ts — pure helpers plus two thin DOM/storage functions
  export type Theme = "light" | "dark";
  export const THEME_KEY = "sluice.theme";
  export function parseSaved(v: string | null): Theme | null;       // only "light" | "dark", anything else → null
  export function resolveTheme(saved: Theme | null, systemDark: boolean): Theme; // saved wins, else system
  export function toggleTheme(t: Theme): Theme;
  export function applyTheme(t: Theme): void;                        // sets document.documentElement.dataset.theme = t
  export const [theme, setTheme]: Signal<Theme>                      // in a separate `themeStore.ts` if Solid imports would break the node tests
  ```
- Rules:
  - At startup, in `index.tsx` before `render`, the theme is resolved from `localStorage[THEME_KEY]` and `matchMedia("(prefers-color-scheme: dark)")`, then applied.
  - While nothing is saved, a `change` listener on that media query re-resolves and applies the theme, so it keeps following Windows.
  - Pressing the toggle applies the opposite theme and saves it under `THEME_KEY`; from then on, system changes are ignored.
  - There is no "follow Windows" control yet; that comes with Settings.
- CSS: `theme.css` loses its `@media (prefers-color-scheme: light)` block.
  - `:root` keeps the dark tokens, plus `color-scheme: dark`.
  - `:root[data-theme="light"]` holds the light tokens, plus `color-scheme: light`.
  - Each scheme is written once.
- Button: an icon button in the top bar after the search field, 48×48, with a focus ring.
  - In dark mode it shows `SunIcon` with `aria-label="Switch to light theme"`.
  - In light mode it shows `MoonIcon` with `aria-label="Switch to dark theme"`.
- Task 8's `ActivityChart` reads colours from the computed style and must rebuild when the `theme` signal changes. It does not rebuild on the media query.

- [ ] **Step 1: Write the failing tests:**
  - `theme.test.ts`:
    - `parseSaved("light") === "light"`, `parseSaved("dark") === "dark"`, `parseSaved("blue") === null`, `parseSaved(null) === null`;
    - `resolveTheme(null, true) === "dark"`, `resolveTheme(null, false) === "light"`, `resolveTheme("light", true) === "light"`, `resolveTheme("dark", false) === "dark"`;
    - `toggleTheme("dark") === "light"`.
  - `styles.test.ts`:
    - update `scheme(light)` to read the `:root[data-theme="light"]` block, so every existing contrast test now runs against it;
    - add `theme_css_has_no_media_scheme`: `theme.css` does not contain `prefers-color-scheme`;
    - add `light_block_sets_color_scheme`: that block has `color-scheme: light`.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3:** Implement. Move the light tokens unchanged into the new selector.
- [ ] **Step 4:** Run the gate, then check in the browser:
  - the toggle flips the scheme;
  - a reload keeps the choice;
  - with `localStorage` cleared, the theme follows the OS (emulate it with Edge's `--force-dark-mode` against the default).

  Take `task7-light.png` and `task7-dark.png` at 1440×900 into the scratchpad.
- [ ] **Step 5:** Commit `feat(app): dark/light theme toggle`.

### Task 8: Live screen

**Files:**
- Create: `app/src/views/Live.tsx`, `app/src/ActivityChart.tsx`, `app/src/live.ts`, `app/src/live.test.ts`
- Modify: `app/src/App.tsx`, `app/src/styles.css`, `app/src/styles.test.ts`, `app/src/icons.tsx` (add `DownIcon`, `UpIcon`, `AppsOnlineIcon`, `DataIcon`, `ExpandIcon` and `CloseIcon`, in the same style)

**Interfaces:**
- Consumes: `State`, `Series`, `View` (Task 6); `formatRate`, `formatClock`, `formatBytes` (Task 4); `filterApps` (Task 6); `theme` signal (Task 7).
- Produces:
  ```ts
  // live.ts
  export function peakLine(p: Peak): string;            // bps 0 → "No traffic yet today"; else `Peak today ${formatRate(p.bps)} · ${formatClock(p.unix_ms)}`
  export function topApps(apps: AppStat[], n: number): AppStat[]; // first n (the snapshot is already busiest-first)
  export function avatarLetter(name: string): string;  // first letter or digit, upper-cased; "?" when there is none
  ```
  **Expand** *(user request, 2026-12-17)*: the Network activity card's header ends with an icon button, `ExpandIcon`, with `aria-label="Expand chart"` and `aria-haspopup="dialog"`.
  - Pressing it opens a modal `<dialog class="chart-dialog">` via `showModal()`. The dialog has an `<h2>` "Network activity", the legend, a close button (`CloseIcon`, `aria-label="Close"`) and a second `ActivityChart` on the same `Series` that fills the dialog.
  - The dialog is about 90vw × 85vh, on `surface-container-high`, with corner extra-large (28px) and a scrim from `::backdrop`.
  - It closes on Esc, the close button, or a click on the backdrop. Focus returns to the expand button.
  - Its chart is created on open and destroyed on close.
  - It keeps updating live.

  `ActivityChart` takes `props.series: Series` and draws uPlot with two series:
  - **Download:** stroke `--sluice-down`, with a fill of the same colour at 20% alpha.
  - **Upload:** stroke `--sluice-up`, dashed `[6, 4]`, no fill.

  It reads the colours with `getComputedStyle` and rebuilds when the `theme` signal (Task 7) changes. It resizes with a `ResizeObserver`. The y-axis values use `formatRate`. It has no cursor legend, but has `role="img"` and an `aria-label` that states the latest down and up rates. It destroys the plot on cleanup.

- [ ] **Step 1: Write the failing tests** in `live.test.ts`:
  - `peakLine({bps:0,unix_ms:0}) === "No traffic yet today"`;
  - `peakLine({bps:26_500_000, unix_ms: new Date(2026,11,17,18,40).getTime()}) === "Peak today 212 Mbps · 18:40"`;
  - `topApps(seven, 5).length === 5`, and its order is kept;
  - `avatarLetter("steam") === "S"`, `avatarLetter("7-Zip") === "7"`, `avatarLetter("") === "?"`, `avatarLetter("·") === "?"`.
  - CSS contract in `styles.test.ts`: `chart_dialog_is_large`: `.chart-dialog` has `width: 90vw` and `height: 85vh`, and `.chart-dialog::backdrop` has a `background`.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement** the Live view from the design:
  - **Stat cards:** a row in an `auto-fit, minmax(210px, 1fr)` grid. Each card has a tonal icon chip, a label, a big number with its unit, and a footnote.
    - **Download:** the rate, then `peakLine(peak_today.down)`.
    - **Upload:** the rate, then `peakLine(peak_today.up)`.
    - **Apps online:** `snap.apps.length`, then "active in the last 10 s".
    - **Since sluiced started:** `formatBytes(down + up)` of `session_total`, then `↓ <bytes> · ↑ <bytes>`.
  - **Second row:** an `auto-fit, minmax(420px, 1fr)` grid holding:
    - the "Network activity" card, with a legend and `ActivityChart`, at a minimum height of 240 px;
    - the "Top apps" card: a plain `<table>` of `topApps(filterApps(..), 5)` with an icon or letter avatar, the name, ↓ and ↑ rates in mono, right-aligned, and a "See all apps" text button that sets the view to `apps`.
  - **Empty states:** connected with no apps reads "No app has used the network in the last 10 seconds." A search with no match reads `No apps match “<query>”`.
- [ ] **Step 4:** Run the gate. Then:
  - Check in the browser that the demo data renders the cards, the chart grows over time, and both schemes look right.
  - Check that Expand opens the large chart, it keeps updating, and Esc returns focus to the button. Add `task7-expanded.png` to the screenshots.
  - Take light and dark screenshots at 1440×900 and at 800×900 into the scratchpad, and attach their paths to the report.
- [ ] **Step 5:** Commit `feat(app): Live dashboard with stat cards, activity chart and top apps`.

### Task 9: User revisions *(user request, 2026-12-17)*

**Files:**
- Modify: `app/src/Shell.tsx`, `app/src/App.tsx`, `app/src/styles.css`, `app/src/styles.test.ts`, `app/src/icons.tsx` (add `MenuIcon`, in the same style), `app/src/ActivityChart.tsx`, `app/src/live.ts`, `app/src/live.test.ts`
- Create: `app/src/drawerStore.ts` (Solid signal plus a `localStorage` read and write; no Solid in anything the node tests import)

**Interfaces:**
- Produces:
  ```ts
  // live.ts
  export function yScale(maxBitsPerSec: number): { top: number; step: number };
  export function axisRate(bitsPerSec: number, unitOf: number): string;
  // drawerStore.ts
  export const DRAWER_KEY = "sluice.drawer";                 // "collapsed" | "expanded"
  export const [collapsed, setCollapsed]: Signal<boolean>;   // read once at startup; storage errors → expanded, skip saving
  ```
  - `yScale`:
    - `step` is the smallest nice number (1, 2, 2.5 or 5 × 10ⁿ) for which `ceil(max * 1.05 / step) ≤ 5`.
    - `top = ceil(max * 1.05 / step) * step`, so the axis has 3–5 steps (4–6 gridlines including 0).
    - For `max ≤ 0`, it returns `{ top: 8000, step: 2000 }` (8 Kbps).
  - `axisRate`: formats a tick in bits per second using the unit of `unitOf` (the axis top), so every label shares one unit. It shows no trailing `.0`, keeps a needed decimal (such as `2.5`), and writes 0 as `0` plus the unit (for example `0 Mbps`).

- [ ] **Step 1: Write the failing tests:**
  - **`yScale`:**
    - `yScale(61_400_000)` → `{ top: 80_000_000, step: 20_000_000 }`.
    - `yScale(1_000_000)` → `{ top: 1_250_000, step: 250_000 }`.
    - `yScale(0)` → `{ top: 8000, step: 2000 }`.
    - `yScale(45_000)` → `{ top: 50_000, step: 10_000 }`; `yScale(2.1e9)` → `{ top: 2.5e9, step: 5e8 }`.
    - For each of `[3_000, 999_999, 7.3e8]` and 200 random values from 1e2 to 1e11: `top >= max`, `top / step` is an integer between 3 and 5, and `step` has the form m×10ⁿ with m in {1, 2, 2.5, 5}.
  - **`axisRate`:**
    - `axisRate(60_000_000, 80_000_000) === "60 Mbps"`;
    - `axisRate(0, 80_000_000) === "0 Mbps"`;
    - `axisRate(250_000, 1_250_000) === "250 Kbps"`;
    - `axisRate(1_250_000, 1_250_000) === "1.25 Mbps"`.
  - **CSS contract in `styles.test.ts`:**
    - `drawer_collapsed_is_rail`: a `.drawer--collapsed` rule sets `width: 80px` and hides `.drawer__label` and `.brand__name`.
    - `no_trust_card`: neither `styles.css` nor `Shell.tsx` contains `trust`.
    - `stats_grid_two_by_two`: `.stats` uses `minmax(min(240px, 100%), 1fr)`.
- [ ] **Step 2:** Run `pnpm --dir app test`. Expected: FAIL.
- [ ] **Step 3: Implement:**
  1. **Remove the "Local only" trust card** completely: markup, CSS, and the `daemon` prop. The snapshot keeps its `daemon` field; the GUI does not show it for now.
  2. **Collapsible drawer:**
     - An icon button (`MenuIcon`) sits at the top of the drawer, with `aria-label` "Collapse sidebar" or "Expand sidebar" and `aria-expanded`.
     - Collapsed, the drawer is an 80 px rail. It shows the logo mark alone (no "Sluice" text) and the nav icons, each with `title` and `aria-label`, and the Support link as its icon.
     - The width changes over 200 ms with M3 standard easing, and not at all under `prefers-reduced-motion`.
     - The state is saved under `DRAWER_KEY`.
     - Below 900 px the drawer is always the rail and the button is hidden.
  3. **Chart y-axis:**
     - The y range is `[0, yScale(maxVisible).top]`, where `maxVisible` is the largest down or up value in the current series.
     - Splits run from 0 to `top` in `step` increments, giving 4–6 gridlines at any size, the expanded dialog included.
     - Labels use `axisRate(v, top)`. Remove `MIN_TOP_BPS` and the old `niceCeil` y logic. Keep `niceCeil` only if something else uses it.
     - Give the x axis enough `size` and right padding that no label overlaps "0" or runs past the plot edge.
  4. **Theme toggle:** the top bar becomes title, search, a flexible spacer, the demo chip (when shown), then the theme button at the far right. The button is vertically centred on the 48 px search pill, with the same right padding as the content cards.
  5. **Stat cards:** `.stats` becomes `repeat(auto-fit, minmax(min(240px, 100%), 1fr))`, giving 4 across at 1440 and 2×2 at 800.
- [ ] **Step 4:** Run the gate. Take screenshots into the scratchpad:
  - `task9-wide.png` (1440×900, dark, drawer expanded);
  - `task9-collapsed.png` (1440×900, drawer collapsed);
  - `task9-800.png` (800×900);
  - `task9-expanded.png` (dialog open);
  - `task9-light.png`.

  Let the demo run at least 15 s first. Check the y-axis top sits just above the peak, and that the toggle lines up at the right.
- [ ] **Step 5:** Commit `feat(app): collapsible sidebar, adaptive chart axis, aligned theme toggle`.

### Task 10: Docs

**Files:**
- Modify: `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`, `README.md` (only where it describes the GUI or units)

- [ ] **Step 1:** In the v1 spec:
  - §8.0 Units: replace "The first live table (PR #9) and `sluice top` show bytes per second. They switch to bits with the dashboard shell." with "The GUI and `sluice top` show bits per second (since the dashboard shell)."
  - §8.3 Theme: name the seed `#0B57D0`, the design's blue.
  - §8.0 drawer:
    - Remove the trust card (user decision): the drawer holds the logo, Live, Apps and Support Sluice, and collapses to a rail (logo mark plus icons) with its state remembered.
    - Remove Pause traffic from the target UI entirely. It is not planned (user decision, 2026-12-17), and the phase table loses it.
  - §8.0 top app bar: add the theme toggle (sun/moon). It follows Windows until pressed, then remembers the choice; Settings will later offer "Follow Windows".
  - §8.3 Theme: the scheme is chosen by `data-theme` on the root, set from the saved choice or the OS.
- [ ] **Step 2:** Run `pnpm --dir app test` (a guard against nothing breaking) and check that the Markdown renders.
- [ ] **Step 3:** Commit `docs: record bits, blue seed and trust card stats`.
