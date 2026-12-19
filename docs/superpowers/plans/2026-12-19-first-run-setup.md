# First-run Setup and Service Status Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The GUI shows whether the Sluice service is missing, stopped, starting or running, and offers Set up or Start with one UAC prompt. A new `sluiced setup` command copies the exe into Program Files when it is elsewhere, then installs and starts the service.

**Architecture:** `sluiced` gains a `setup` command (`cli`, `installpath`, `service`). The Tauri backend gains two small modules: `service` (read the service state from the Service Control Manager without admin rights) and `elevate` (run `sluiced.exe` with the `runas` verb and map the result). The SolidJS front end gets a pure banner chooser (`serviceBanner.ts`) and polls the state while the daemon is not connected.

**Tech Stack:** Rust (windows-service 0.8 in the daemon, windows-sys 0.61 in the app), Tauri 2, SolidJS, TypeScript with `node --test`.

**Spec:** `docs/superpowers/specs/2026-12-19-first-run-setup-design.md`; parent `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` §9 and §8.2; builds on `docs/superpowers/specs/2026-12-18-service-plumbing-design.md`.

## Global Constraints

- MSRV 1.89. Gate before every commit that touches Rust: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, run with `set -o pipefail` so a pipe cannot hide a failure. Gate for front-end changes: `pnpm --dir app test` and `pnpm --dir app build`.
- No new crates. New `windows-sys` features are free (the app crate expects `Win32_System_Services`, `Win32_System_Threading`, `Win32_System_Registry`; add whatever the compiler asks for).
- `unsafe` only in thin, commented FFI wrappers. The workspace denies `unsafe_op_in_unsafe_fn`.
- New Windows code is `cfg(windows)` with a non-Windows stub where the module is shared. Linux must still build and pass `cargo test --workspace`; the daemon's Windows-only modules carry `#![cfg_attr(not(windows), allow(dead_code))]`.
- No semicolons in user-facing text. Use full stops.
- Pinned values: service name `Sluice`; destination `%ProgramFiles%\Sluice\sluiced.exe`; exit codes `0` done, `1` failed, `2` bad arguments, `3` needs administrator rights; UAC cancelled is Win32 error `1223`; the daemon state names stay `not_installed`, `stopped`, `start_pending`, `running`, `stop_pending` for `sluiced status`; the GUI's names are `not_installed`, `stopped`, `starting`, `running`, `stopping`, `unknown`.
- The GUI never elevates by itself and never without a click. The elevated command line is fixed (`setup` or `start`), never built from input.
- Commits: a title and one short paragraph, no lists, sections or trailers. Do not add a Co-authored-by line or a "Generated with" line.

## Review Focus

1. **Setup over a running service from a different exe (the upgrade case).** Copying onto a running exe fails, so setup stops the service first. Pinned by Task 2's lifecycle test.
2. **Setup run from the destination itself, or from anywhere under Program Files.** It must not copy a file onto itself, and must not move a good install. Pinned by Task 2's `installpath` tests.
3. **UAC declined versus setup failed.** Declining is not an error: it must read as "cancelled" with the button still there. Pinned by Task 4's `classify` tests.
4. **`sluiced.exe` missing next to the app.** A clear message and no button, not a UAC prompt for a file that is not there. Pinned by Tasks 4 and 5.
5. **Double click on Set up.** A second click while the prompt is open must not start a second elevated run. Pinned by Task 5's banner tests (the action is disabled while busy).

---

### Task 1: The `setup` command line

**Files:**
- Modify: `crates/sluice-daemon/src/cli.rs`
- Test: same file, `mod tests`

**Interfaces:**
- Produces: `Command::Setup { allow_any_path: bool, dir: Option<std::path::PathBuf> }`. Accepted forms: `setup`, `setup --allow-any-path`, `setup --allow-any-path --dir <path>`, with the two flags in either order and each at most once. `--dir` without `--allow-any-path` is a `UsageError`. The `USAGE` text lists `setup [--allow-any-path [--dir <path>]]`.

- [ ] **Step 1: Write the failing tests** in `cli.rs`: `setup_alone`, `setup_with_allow_any_path`, `setup_with_dir_and_flag_in_either_order` (expects `dir: Some(PathBuf::from(r"C:\x"))`), `setup_dir_without_allow_any_path_is_refused` (the error text mentions `--allow-any-path`), `setup_dir_needs_a_value`, `setup_repeated_flag_is_refused`.
- [ ] **Step 2: Run** `cargo test -p sluice-daemon cli` — Expected: FAIL (no `Command::Setup`).
- [ ] **Step 3: Implement** the variant and parse arm. The existing `flag` helper takes one flag only, so `setup` gets its own small loop over the arguments.
- [ ] **Step 4: Run** `cargo test -p sluice-daemon cli` — Expected: PASS. The `run` function's `match` in `service.rs` needs a `Command::Setup { .. } => return EXIT_USAGE` placeholder arm so the crate compiles; Task 2 replaces it.
- [ ] **Step 5: Commit** `feat(daemon): parse the setup command`.

### Task 2: `sluiced setup`

**Files:**
- Modify: `crates/sluice-daemon/src/installpath.rs`, `crates/sluice-daemon/src/service.rs`, `crates/sluice-daemon/tests/service_lifecycle.rs`
- Test: `installpath.rs` `mod tests`, and the lifecycle test file

**Interfaces:**
- Consumes: `Command::Setup { allow_any_path, dir }` (Task 1); `installpath::is_safe_location(exe: &Path, roots: &[PathBuf]) -> bool`, `installpath::install_roots() -> Vec<PathBuf>`; in `service.rs`: `install(name, exe, allow_any_path)`, `start(name)`, `stop_service(&Service)`, `open(name, access)`, `settle`, the elevation check at the top of `run`.
- Produces: in `installpath.rs`: `pub enum SetupPlan { InPlace, CopyTo(PathBuf) }` and `pub fn setup_destination(exe: &Path, roots: &[PathBuf], dir: Option<&Path>) -> Result<SetupPlan, String>`. In `service.rs`: `fn setup_command(name: &str, allow_any_path: bool, dir: Option<&Path>) -> Result<()>` and a shared `fn install_from(name: &str, exe: &Path, allow_any_path: bool) -> Result<()>` (the body of today's `install_command` after `current_exe`, including the data-folder lock), used by both.

Rules for `setup_destination`: with `dir: Some(d)` the destination is `d\sluiced.exe`, and the plan is `InPlace` if `exe` already is that file. With `dir: None`, the plan is `InPlace` if `is_safe_location(exe, roots)`, else `CopyTo(<first root>\Sluice\sluiced.exe)`; no roots is `Err("ProgramFiles is not set")`. "Already is that file" compares the case-folded path components, as `is_safe_location` does, with no file-system access.

- [ ] **Step 1: Write the failing unit tests** in `installpath.rs`: `setup_in_program_files_stays_in_place` (`C:\Program Files\Sluice\sluiced.exe` and `C:\Program Files\Other App\sluiced.exe` both `InPlace`), `setup_elsewhere_copies_to_program_files_sluice` (`C:\Users\me\Downloads\sluiced.exe` gives `CopyTo(C:\Program Files\Sluice\sluiced.exe)`), `setup_destination_ignores_case` (`C:\PROGRAM FILES\sluice\SLUICED.EXE` is `InPlace`), `setup_with_dir_copies_there`, `setup_with_dir_already_there_stays_in_place`, `setup_without_program_files_is_an_error`, `a_program_files_lookalike_is_copied` (`C:\Program Files Evil\sluiced.exe` is `CopyTo`).
- [ ] **Step 2: Run** `cargo test -p sluice-daemon installpath` — Expected: FAIL.
- [ ] **Step 3: Implement** `SetupPlan` and `setup_destination` on top of the existing `components()` helper.
- [ ] **Step 4: Run** `cargo test -p sluice-daemon installpath` — Expected: PASS.
- [ ] **Step 5: Write the failing lifecycle test** `setup_copies_runs_and_replaces` in `tests/service_lifecycle.rs`, gated exactly like the existing test (`SLUICE_TEST_SERVICE=1`, asserts elevation, panics if unelevated). Both lifecycle tests share the real pipe and data folder, so add a `static SERIAL: std::sync::Mutex<()>` that both hold for their whole run. The test: copy the binary to temp folder A and run `setup --allow-any-path --dir <B>` from it; assert `B\sluiced.exe` exists, `status --json` says `running`, and one snapshot arrives over the pipe. Then copy the binary to temp folder C and run `setup --allow-any-path --dir <B>` from there while the service runs from B; assert it succeeds, the status is `running` again, and `B\sluiced.exe` has the size of the new binary. Run setup once more from `B\sluiced.exe` itself (the in-place case) and assert success. A `Cleanup` guard stops and uninstalls and removes the folders, also on failure.
- [ ] **Step 6: Run** `SLUICE_TEST_SERVICE=1 cargo test -p sluice-daemon --test service_lifecycle` in an unelevated shell — Expected: the new test FAILS with "not elevated" (proves the gate is live). Without the variable it skips. The real run is on CI.
- [ ] **Step 7: Implement `setup_command`** and the `Command::Setup` arm in `run` (it needs elevation like install). Sequence: `current_exe`; `setup_destination` with `install_roots()` and `dir`; for `CopyTo(dst)`: if the service exists, `stop_service` it (settling pending states first), `create_dir_all` the parent, `fs::copy` the exe over `dst`; then `install_from(name, &dst_or_exe, allow_any_path)`; then `start(name)`. On success print `Sluice is set up and running from <path>.`. A message names the step that failed. `--allow-any-path` prints the same warning `install` prints.
- [ ] **Step 8: Run** the gate (`cargo fmt --all`, clippy, `cargo test --workspace`) — Expected: all pass; the elevated tests skip locally. Push and read the CI Windows job: the lifecycle test must have run (a non-elevated runner fails it by design).
- [ ] **Step 9: Commit** `feat(daemon): add sluiced setup`.

### Task 3: Service state in the app backend

**Files:**
- Create: `app/src-tauri/src/service.rs`
- Modify: `app/src-tauri/src/main.rs` (module, `generate_handler!`), `app/src-tauri/Cargo.toml` (windows-sys features)
- Test: `service.rs` `mod tests`

**Interfaces:**
- Produces: `pub enum ServiceState { NotInstalled, Stopped, Starting, Running, Stopping, Unknown }` (`Serialize`, `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq`, serde `rename_all = "snake_case"`, so it serialises as a plain string); `pub fn state_from_raw(current_state: u32) -> ServiceState` (1 Stopped, 2 and 5 Starting, 3 Stopping, 4, 6 and 7 Running, anything else Unknown); `pub fn exe_from_command_line(cmd: &str) -> Option<PathBuf>` (the quoted part, or the text up to the first space when unquoted); `pub fn registered_exe() -> Option<PathBuf>` (the service's configured command line, through `exe_from_command_line`); `#[tauri::command] pub fn service_state() -> ServiceState`. The service name is the constant `"Sluice"`. Internal `fn query_state(name: &str) -> ServiceState` so a test can use another name.
- Non-Windows: `service_state` returns `Unknown`, `registered_exe` returns `None`.

- [ ] **Step 1: Write the failing tests**: `state_from_raw_maps_every_scm_state`, `exe_from_command_line_reads_a_quoted_path` (`"C:\Program Files\Sluice\sluiced.exe" service`), `exe_from_command_line_reads_an_unquoted_path`, `exe_from_command_line_of_nothing_is_none`, `state_serialises_as_a_snake_case_string` (`"not_installed"`), and, on Windows, `a_missing_service_is_not_installed` calling `query_state` with a name that cannot exist (`SluiceNoSuchService-<pid>`), which runs for real unelevated.
- [ ] **Step 2: Run** `cargo test -p sluice-app service` — Expected: FAIL.
- [ ] **Step 3: Implement** with `OpenSCManagerW` (connect right only), `OpenServiceW` (query rights only), `QueryServiceStatusEx`, `QueryServiceConfigW`, wrapped in one small RAII handle type that calls `CloseServiceHandle`. Error 1060 is `NotInstalled`; any other failure is `Unknown`. Register `service::service_state` in `generate_handler!`.
- [ ] **Step 4: Run** `cargo test -p sluice-app service` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(app): read the service state without admin rights`.

### Task 4: Elevated Set up and Start

**Files:**
- Create: `app/src-tauri/src/elevate.rs`
- Modify: `app/src-tauri/src/main.rs`, `app/src-tauri/Cargo.toml`
- Test: `elevate.rs` `mod tests`

**Interfaces:**
- Consumes: `service::registered_exe() -> Option<PathBuf>` (Task 3).
- Produces: `#[derive(Serialize, Debug, PartialEq, Eq)] #[serde(tag = "result", rename_all = "snake_case")] pub enum Elevated { Done, Cancelled, Failed { code: u32 }, NoDaemonExe }`; `pub fn classify(launch: Result<u32, u32>) -> Elevated` where `Ok` is the elevated process's exit code and `Err` is the shell's error code (`Ok(0)` Done, `Ok(n)` Failed, `Err(1223)` Cancelled, `Err(n)` Failed); `pub fn daemon_next_to(app_exe: &Path) -> PathBuf` (`sluiced.exe` in the same folder); `#[tauri::command] pub async fn setup_service() -> Elevated` and `start_service() -> Elevated`, each doing its blocking work on `tauri::async_runtime::spawn_blocking`.
- Behaviour: Set up runs `daemon_next_to(current_exe)` with the argument `setup`; Start runs `registered_exe()` with `start`. A file that does not exist is `NoDaemonExe` with no prompt. The launch uses `ShellExecuteExW` with verb `runas`, `SW_HIDE`, `SEE_MASK_NOCLOSEPROCESS`, waits at most 120 s for the process, reads its exit code and closes the handle. A wait that times out is `Failed { code: 258 }`. Non-Windows: `Failed { code: 1 }`.

- [ ] **Step 1: Write the failing tests**: `classify_zero_is_done`, `classify_cancelled_is_not_a_failure` (`Err(1223)` is `Cancelled`), `classify_other_codes_fail_with_the_code` (`Ok(1)` and `Err(5)`), `daemon_is_found_next_to_the_app`, `a_missing_daemon_is_reported_without_prompting` (the inner launch function given a path that does not exist returns `NoDaemonExe` and never calls the shell; make the launcher an argument so the test can pass one that panics), `results_serialise_with_a_result_tag` (`{"result":"cancelled"}` and `{"result":"failed","code":5}`).
- [ ] **Step 2: Run** `cargo test -p sluice-app elevate` — Expected: FAIL.
- [ ] **Step 3: Implement** as above. Register both commands in `generate_handler!`.
- [ ] **Step 4: Run** `cargo test -p sluice-app elevate` — Expected: PASS. The real UAC path cannot run unattended; it is covered by the live check in Task 6.
- [ ] **Step 5: Commit** `feat(app): run Set up and Start with one UAC prompt`.

### Task 5: The banner

**Files:**
- Create: `app/src/serviceBanner.ts`, `app/src/serviceBanner.test.ts`
- Modify: `app/src/types.ts`, `app/src/App.tsx`, `app/src/styles.css`

**Interfaces:**
- Consumes: Tauri commands `service_state` (returns `ServiceState`), `setup_service` and `start_service` (return `Elevated`), and the existing `DaemonStatus`.
- Produces in `types.ts`: `ServiceState = "not_installed" | "stopped" | "starting" | "running" | "stopping" | "unknown"` and `Elevated = { result: "done" } | { result: "cancelled" } | { result: "failed"; code: number } | { result: "no_daemon_exe" }`. In `serviceBanner.ts`: `export type Action = "setup" | "start"`, `export interface Banner { text: string; action: { kind: Action; label: string; busy: boolean } | null }`, and `export function bannerFor(i: { status: DaemonStatus | null; service: ServiceState | null; busy: Action | null; last: { action: Action; result: Elevated } | null }): Banner | null`.

Rules for `bannerFor`: `null` when the daemon is connected or its status is not known yet. A version mismatch keeps today's text with no action. For `not_running`, by service state: `not_installed` gives "Sluice needs its background service to see per-app traffic. Windows will ask for administrator rights once to install it." with action Set up; `stopped` gives "The Sluice service is installed but stopped." with Start; `starting` and `stopping` give "The Sluice service is starting." and "The Sluice service is stopping." with no action; `running` gives "Connecting to the Sluice service."; `unknown` or `null` keeps today's text, "Sluice service is not running (start sluiced as administrator)", with no action. While `busy` equals the action's kind, `busy: true` and the label is "Setting up" or "Starting". A `last` result replaces the text while the action is still offered: cancelled gives "Setup was cancelled. Sluice cannot show live traffic without it." (or "Start was cancelled. ..." for Start), failed gives "Setup failed (code N). Run sluiced setup from an administrator terminal to see why." (or "Start failed (code N). Run sluiced start from an administrator terminal to see why."), and `no_daemon_exe` gives "Sluice cannot find sluiced.exe next to the app." with no action.

- [ ] **Step 1: Write the failing tests** in `serviceBanner.test.ts`, one case each: connected and unknown status give `null`; mismatch text unchanged; each service state above; busy disables the action (`busy: true`) so a second click is not offered; cancelled and failed for both actions; `no_daemon_exe` has no action; and `no banner text contains a semicolon` over every combination of status, service state and last result.
- [ ] **Step 2: Run** `pnpm --dir app test` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `serviceBanner.ts` and the types.
- [ ] **Step 4: Run** `pnpm --dir app test` — Expected: PASS.
- [ ] **Step 5: Wire `App.tsx`.** Replace the not-running and mismatch `Match` blocks with one `bannerFor` call. In `onMount` (Tauri only), poll `invoke<ServiceState>("service_state")` every 2 s while the status is not `connected`, and once right after an action finishes. A click handler ignores clicks while `busy` is set, sets `busy`, awaits `setup_service` or `start_service`, stores `last` (cleared on `done`), clears `busy`, and refreshes the state. `ServiceBanner` takes a `Banner` and renders a button when `action` is set, disabled while busy. Add `.banner__action` to `styles.css` as an M3 filled tonal button that follows the banner's layout and wraps on narrow windows; reuse the existing theme tokens.
- [ ] **Step 6: Run** `pnpm --dir app test` and `pnpm --dir app build` — Expected: both pass (the build runs `tsc --noEmit`). Check the banner on the dev server in the browser (demo mode has no daemon, so the banner does not show there; confirm only that nothing else changed).
- [ ] **Step 7: Commit** `feat(app): show the service state and offer Set up or Start`.

### Task 6: Docs, gates and the PR

**Files:**
- Modify: `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`, `docs/superpowers/specs/2026-12-19-first-run-setup-design.md`

- [ ] **Step 1: Amend the design doc** where the plan differs. A process started with `runas` cannot hand back its output, so the failure banner shows the exit code and points to `sluiced setup` in an administrator terminal, not the first line of the error. Record that in the design doc's banner section.
- [ ] **Step 2: Update the v1 design.** §9 "In-app behaviour": the sentence "Until the installer exists, developers start `sluiced` by hand ..." now names the GUI's Set up button as the first-run path, and keeps `pnpm dev:live`. The phase 6 row: PR 2 is built, pending a live check; still to come: Settings, the installer and portable ZIP, the release pipeline.
- [ ] **Step 3: Run the full gate** — `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm --dir app test`, `pnpm --dir app build`, with `set -o pipefail`. Expected: all pass.
- [ ] **Step 4: Commit** `docs: first-run setup status`, then final whole-branch review as the executing-plans skill says.
- [ ] **Step 5: Open the PR** `feat: first-run setup and service status`. The body is one short paragraph and says what was not verified: the real UAC prompt and the portable-folder run, which need an administrator and a human to click. Then the by-hand live check from the design doc: unpack the release GUI and `sluiced.exe` in a normal folder, click Set up, accept UAC, watch the banner clear; stop the service and click Start; decline UAC once.
