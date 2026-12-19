# Settings Screen Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Settings view with four cards: the service (Repair, Start, Stop, Uninstall, each behind one UAC prompt), the theme (Follow Windows, Light, Dark), "Open Sluice when I sign in", and a read-only note on how long history is kept.

**Architecture:** The app backend's elevated launcher (`elevate.rs`) becomes one command that takes a fixed action name. A new `autostart.rs` reads and writes one per-user Run-key value. The front end gets pure helpers (`settings.ts`, theme preference in `theme.ts` and `themeStore.ts`), a `views/Settings.tsx`, and a drawer entry. `App.tsx` generalises its Set up and Start handler to every action.

**Tech Stack:** Rust (Tauri 2, windows-sys 0.61), SolidJS, TypeScript with `node --test`.

**Spec:** `docs/superpowers/specs/2026-12-19-settings-screen-design.md`; builds on `2026-12-19-first-run-setup-design.md`.

## Global Constraints

- MSRV 1.89. Gate before every commit that touches Rust: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, run with `set -o pipefail`. Gate for front-end changes: `pnpm --dir app test` and `pnpm --dir app build`.
- No new crates. New `windows-sys` features are free (the app crate already has `Win32_System_Registry`).
- `unsafe` only in thin, commented FFI wrappers. New Windows code is `cfg(windows)` with a non-Windows stub, and Linux must still build.
- No semicolons in user-facing text. Use full stops.
- Pinned values: Run key `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value name `Sluice`, data the quoted path of the GUI's own exe. Elevated action names and their fixed arguments: `setup` runs `setup`, `start` runs `start`, `stop` runs `stop`, `uninstall` runs `uninstall`, `uninstall_purge` runs `uninstall --purge-data`. Repair is the action `setup`. Retention text: "Per-minute detail is kept 31 days and per-day totals 2 years." (mirrors `MINUTE_RETENTION_DAYS` 31 and `DAY_RETENTION_DAYS` 730 in `sluice-store`). Data folder text: `%ProgramData%\Sluice`.
- The GUI never elevates by itself and never without a click. Uninstall keeps history unless its box is ticked.
- Commits: a title and one short paragraph, no lists, sections or trailers. Do not add a Co-authored-by line or a "Generated with" line.

## Review Focus

1. **Uninstall must keep history unless the box is ticked.** The box starts unticked, Cancel runs nothing, and only a ticked box maps to `uninstall_purge`. Pinned by Task 4's mapping tests.
2. **An unknown action name from the webview must be refused, not run.** Pinned by Task 1's parse test.
3. **A Startup entry that points at another exe (a moved portable folder) reads as off, and turning it on repoints it.** Pinned by Task 2.
4. **After Stop or Uninstall the cards must not offer stale buttons.** Buttons come only from the polled service state, and pending states offer none. Pinned by Task 4's state-to-actions tests.
5. **Follow Windows after pressing the top-bar toggle must follow the system again, live.** The toggle sets an explicit choice, and Follow Windows must clear it and re-enable the media-query listener. Pinned by Task 3.

---

### Task 1: One elevated launcher for every action

**Files:**
- Modify: `app/src-tauri/src/elevate.rs`, `app/src-tauri/src/main.rs`, `app/src/App.tsx`
- Test: `elevate.rs` `mod tests`

**Interfaces:**
- Consumes: `classify(Result<u32, u32>) -> Elevated`, `daemon_next_to(&Path) -> PathBuf`, `run(exe, args, launch) -> Elevated`, `launch_elevated`, `service::registered_exe() -> Option<PathBuf>` (all from PR 2).
- Produces: `#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)] #[serde(rename_all = "snake_case")] pub enum Action { Setup, Start, Stop, Uninstall, UninstallPurge }`; `impl Action { pub fn arguments(self) -> &'static str; pub fn runs_from_app_folder(self) -> bool }` (true only for `Setup`); `#[tauri::command] pub async fn run_service_action(action: Action) -> Elevated`. It replaces `setup_service` and `start_service`, which are removed from `generate_handler!`.

- [ ] **Step 1: Write the failing tests**: `arguments_are_fixed_words` (the five pairs in Global Constraints), `only_setup_runs_from_the_app_folder`, `an_unknown_action_is_refused` (`serde_json::from_str::<Action>("\"format_disk\"")` is an error, and so are `"Setup"` and `""`), `actions_parse_from_snake_case` (`"uninstall_purge"` gives `UninstallPurge`).
- [ ] **Step 2: Run** `cargo test -p sluice-app elevate` — Expected: FAIL (no `Action`).
- [ ] **Step 3: Implement** `Action` and `run_service_action`: `Setup` runs `daemon_next_to(current_exe)`, every other action runs `registered_exe()`, and no exe is `NoDaemonExe`. Remove `setup_service` and `start_service`, and register the new command.
- [ ] **Step 4: Update `App.tsx`:** the banner's `act` now calls `invoke<Elevated>("run_service_action", { action: kind })`. Behaviour is unchanged.
- [ ] **Step 5: Run** the Rust gate and `pnpm --dir app test` and `pnpm --dir app build` — Expected: all pass.
- [ ] **Step 6: Commit** `feat(app): run any service action with one UAC prompt`.

### Task 2: Open Sluice at sign-in

**Files:**
- Create: `app/src-tauri/src/autostart.rs`
- Modify: `app/src-tauri/src/main.rs` (module, `generate_handler!`)
- Test: `autostart.rs` `mod tests`

**Interfaces:**
- Produces: `fn is_on(key: &str, exe: &Path) -> bool` and `fn set(key: &str, exe: &Path, on: bool) -> Result<(), String>` against a registry key path under `HKEY_CURRENT_USER`; `const RUN_KEY: &str` (the Run key path) and `const VALUE: &str = "Sluice"`; `#[tauri::command] pub fn autostart_state() -> bool` and `#[tauri::command] pub fn autostart_set(on: bool) -> Result<bool, String>` (returns the state read back), both using `RUN_KEY` and the GUI's own exe. Non-Windows: `false` and an error.

- [ ] **Step 1: Write the failing tests** against a key `Software\Sluice-Test-<pid>` that a drop guard deletes, run for real and unelevated: `on_then_off`, `a_value_for_another_exe_reads_as_off`, `turning_on_repoints_a_value_for_another_exe`, `off_when_there_is_no_value_is_fine`, `a_path_with_spaces_is_quoted` (the stored data is the path in double quotes).
- [ ] **Step 2: Run** `cargo test -p sluice-app autostart` — Expected: FAIL.
- [ ] **Step 3: Implement** with `RegCreateKeyExW`, `RegSetValueExW` (REG_SZ), `RegGetValueW` (two-call size pattern), `RegDeleteValueW` (a missing value is success) and `RegCloseKey` behind one RAII handle. `is_on` compares the stored text to the quoted exe path, case-insensitively.
- [ ] **Step 4: Run** `cargo test -p sluice-app autostart` — Expected: PASS. Then the Rust gate.
- [ ] **Step 5: Commit** `feat(app): open Sluice at sign-in from a per-user Run entry`.

### Task 3: Theme preference

**Files:**
- Modify: `app/src/theme.ts`, `app/src/themeStore.ts`
- Test: `app/src/theme.test.ts`

**Interfaces:**
- Produces in `theme.ts`: `export type ThemePreference = "system" | "light" | "dark"`; `preferenceOf(saved: Theme | null): ThemePreference` (null is `system`); `clearSaved(storage: ThemeStorage | undefined): void` (removes `THEME_KEY`, ignores missing or blocked storage); `ThemeStorage` gains an optional `removeItem?(key: string): void`. In `themeStore.ts`: `export const preference: Accessor<ThemePreference>` and `export function choosePreference(p: ThemePreference): void`.

- [ ] **Step 1: Write the failing tests:** `preferenceOf` for null, light and dark; `clearSaved` removes the key; `clearSaved` ignores storage that throws and storage with no `removeItem`; after `saveTheme` then `clearSaved`, `readSaved` is null.
- [ ] **Step 2: Run** `pnpm --dir app test` — Expected: FAIL.
- [ ] **Step 3: Implement the helpers.** `choosePreference("system")` clears the saved choice, resets the `pressed` flag so the system listener acts again, and applies the system's current theme. `"light"` and `"dark"` save and apply, and set `pressed`. `initTheme` sets `preference` from storage, and `flipTheme` sets it to the new explicit theme.
- [ ] **Step 4: Run** `pnpm --dir app test` and `pnpm --dir app build` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): choose Follow Windows, Light or Dark`.

### Task 4: Settings logic

**Files:**
- Create: `app/src/settings.ts`, `app/src/settings.test.ts`
- Modify: `app/src/types.ts`

**Interfaces:**
- Produces in `types.ts`: `ElevatedAction = "setup" | "start" | "stop" | "uninstall" | "uninstall_purge"`. In `settings.ts`: `export type ServiceAction = "setup" | "start" | "stop" | "repair" | "uninstall"`; `serviceCard(state: ServiceState | null): { label: string; actions: ServiceAction[] }`; `elevatedAction(a: ServiceAction, purge: boolean): ElevatedAction`; `actionLabel(a: ServiceAction): string`; `resultText(a: ServiceAction, r: Elevated): string | null` (`null` for done); and the string constants `RETENTION_TEXT`, `DATA_FOLDER_TEXT`, `STARTUP_NOTE` ("Without a tray, the window opens when you sign in.").

State to card: `not_installed` is "Not installed" with `setup`; `stopped` is "Stopped" with `start`, `repair`, `uninstall`; `running` is "Running" with `stop`, `repair`, `uninstall`; `starting` is "Starting" and `stopping` is "Stopping", with no actions; `unknown` or `null` is "Unknown", with no actions. Result texts: cancelled is "<Action> was cancelled." and failed is "<Action> failed (code N). Run sluiced <word> from an administrator terminal to see why." (word: `setup`, `start`, `stop`, `uninstall`), where Repair uses `setup`; `no_daemon_exe` is "Sluice cannot find sluiced.exe." for every action.

- [ ] **Step 1: Write the failing tests:** one per state above; `repair maps to setup`; `uninstall maps to uninstall unless purge is ticked, then uninstall_purge` and `purge is ignored for every other action`; the result texts; `RETENTION_TEXT` equals the pinned sentence; and `no Settings text contains a semicolon` over every state, action and result.
- [ ] **Step 2: Run** `pnpm --dir app test` — Expected: FAIL.
- [ ] **Step 3: Implement** `settings.ts` and the type.
- [ ] **Step 4: Run** `pnpm --dir app test` and `pnpm --dir app build` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): the Settings screen's rules`.

### Task 5: The Settings view

**Files:**
- Create: `app/src/views/Settings.tsx`
- Modify: `app/src/Shell.tsx`, `app/src/store.ts`, `app/src/icons.tsx`, `app/src/App.tsx`, `app/src/styles.css`

**Interfaces:**
- Consumes: `serviceCard`, `elevatedAction`, `actionLabel`, `resultText`, the text constants (Task 4); `preference`, `choosePreference` (Task 3); Tauri commands `autostart_state`, `autostart_set` (Task 2) and `run_service_action` (Task 1).
- Produces: `View` gains `"settings"`; a Settings drawer entry with a new `SettingsIcon`; `Settings` takes `{ service: ServiceState | null; busy: ElevatedAction | null; last: { action: ServiceAction; result: Elevated } | null; inTauri: boolean; onAction: (a: ElevatedAction, shown: ServiceAction) => void }`. `App.tsx` generalises `act` to take any `ElevatedAction`; the banner passes `busy` only when it is `setup` or `start`.

- [ ] **Step 1: Wire the view.** Add `"settings"` to `View`, the drawer `NAV`, `TITLES` and `SEARCH` (the top-bar search is not used here: show it disabled with the placeholder "Search"), and the `Switch` in `App.tsx`. Add `SettingsIcon`.
- [ ] **Step 2: Build the four cards** from the design doc, using the existing M3 card styles. Service: the state label, one button per action, disabled while `busy`; the result text under it; Uninstall opens an inline confirmation with the pinned wording, an unticked "Also delete my history" box, Cancel and Remove. Appearance: three radio choices bound to `preference` and `choosePreference`. Startup: a switch bound to `autostart_state` and `autostart_set` (disabled outside Tauri), with `STARTUP_NOTE`. Data: `RETENTION_TEXT` and `DATA_FOLDER_TEXT`.
- [ ] **Step 3: Run** `pnpm --dir app test` and `pnpm --dir app build` — Expected: both pass. Check the view on the Vite dev server in a browser (demo mode: Service shows Unknown, Startup is disabled) and look for layout breaks at 800 px wide, the window's minimum.
- [ ] **Step 4: Commit** `feat(app): add the Settings screen`.

### Task 6: Docs, gates and the PR

**Files:**
- Modify: `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`

- [ ] **Step 1: Update the v1 design.** §8.1 item 6 and the phase 6 row: PR 3 (Settings) is built, pending a live check, design `2026-12-19-settings-screen-design.md`; still to come: the installer wizard and portable ZIP, the release pipeline.
- [ ] **Step 2: Run the full gate** — `cargo fmt --all`, clippy, `cargo test --workspace`, `pnpm --dir app test`, `pnpm --dir app build`, with `set -o pipefail` — Expected: all pass.
- [ ] **Step 3: Commit** `docs: Settings screen status`, then the final whole-branch review as the executing-plans skill says.
- [ ] **Step 4: Open the PR** `feat: Settings screen`. The body is one short paragraph and says what was not verified: every elevated action with a real UAC prompt, the sign-in entry across a sign out, and Windows 10. Then the by-hand live check from the design doc.
