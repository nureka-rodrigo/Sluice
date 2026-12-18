# Service Plumbing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `sluiced` runs as a Windows service and manages itself with `install`, `uninstall`, `start`, `stop` and `status` commands, locks its data folder and logs to a file when it has no console.

**Architecture:** New modules in `sluice-daemon`: `cli` (argument parsing), `installpath` (safe-location rule), `logfile` (capped log writer), `datadir` (data folder path and ACL, moved out of `history.rs`) and `service` (SCM management plus the service entry point, `cfg(windows)`). `serve()` in `main.rs` takes its shutdown signal as an argument so the console and the service share one shutdown path. SCM calls go through the `windows-service` crate.

**Tech Stack:** Rust (windows-service 0.8, windows-sys 0.61, tokio, tracing-subscriber).

**Spec:** `docs/superpowers/specs/2026-12-18-service-plumbing-design.md`; parent `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` §9.

## Global Constraints

- MSRV 1.89. Gate before every commit: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. No front-end changes, so no `pnpm` gate.
- One new crate only: `windows-service` (small, a download of well under 1 MB, fine by day). Anything larger: stop and report, downloads happen 00:00–07:00. New `windows-sys` *features* are free.
- `unsafe` only in thin commented FFI wrappers (ACL code). No new `unsafe` for the service handshake.
- New Windows code is `cfg(windows)`. Linux must still build and pass `cargo test --workspace`.
- Idle footprint unchanged: <30 MB RAM, <1% CPU. Nothing new on the capture path.
- Pinned by the spec: service name `Sluice`; display name "Sluice network monitor"; LocalSystem; automatic start, not delayed; failure actions restart after 5 s, 30 s, 60 s with the counter reset after one day; StopPending wait hint 10 s; log file `<data folder>\logs\sluiced.log` capped at 5 MB, one old file `sluiced.log.1`; data-folder DACL `D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)`; exit codes `0` done, `1` failed, `2` bad arguments, `3` needs administrator rights; allowed install roots `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%SystemRoot%`.
- Tests that need administrator rights skip when unelevated (`sluice_ipc::transport::is_elevated()`), as in `server.rs`.
- Daemon never elevates itself. Logs name request kinds only, never content.
- Commits: conventional title plus one short paragraph, no AI trailer or attribution line. Files valid UTF-8; never write files with PowerShell `Set-Content`/`Out-File`.

## Review Focus

- A path that only looks like Program Files (`C:\Program Files Evil\sluiced.exe`, `C:\Program Files\..\Users\x\sluiced.exe`, different letter case) must be refused. Task 2.
- A service path with spaces must be quoted in the registered command line, or Windows may run a different binary. Task 6.
- Running a command twice is harmless: `install` on an existing service repairs it, `start` on a running service and `stop` on a stopped one succeed, `uninstall` when not installed succeeds. Task 6.
- A standard user can run `status` (it must open the SCM and the service with query rights only) and gets exit code `3` from the others, not a raw error. Tasks 1 and 6.
- A log folder that cannot be written (full disk, no rights) must never stop the daemon, and an existing `history.db` from an older build must still open after the folder is locked. Tasks 3 and 4.

---

### Task 1: Command line

**Files:**
- Create: `crates/sluice-daemon/src/cli.rs`
- Modify: `crates/sluice-daemon/src/main.rs`

**Interfaces:**
- Produces:
  - `pub enum Command { Console, Service, Install { allow_any_path: bool }, Uninstall { purge_data: bool }, Start, Stop, Status { json: bool } }`
  - `pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, UsageError>` (args exclude the program name)
  - `pub struct UsageError(pub String)` with `Display`
  - `pub const EXIT_OK: u8 = 0; EXIT_FAILED: u8 = 1; EXIT_USAGE: u8 = 2; EXIT_NEEDS_ADMIN: u8 = 3;`

- [ ] **Step 1: Branch.** `git branch -m feat/service-plumbing` (the design doc is already committed on `docs/service-plumbing-design`).
- [ ] **Step 2: Write failing tests** in `cli.rs`: `no_arguments_is_console`; `service_word_is_service`; `install_flag` (`install` → `allow_any_path: false`, `install --allow-any-path` → true); `uninstall_flag` (`--purge-data`); `status_json`; `unknown_word_is_usage_error`; `unknown_flag_is_usage_error` (`start --now`); `extra_argument_is_usage_error` (`stop now`); `help_is_usage_error_with_the_command_list`.
- [ ] **Step 3: Run** `cargo test -p sluice-daemon cli::` — expect FAIL (module missing).
- [ ] **Step 4: Implement** `parse` by hand (no clap). The `UsageError` text lists the five commands.
- [ ] **Step 5: Wire `main.rs`:** `mod cli;`. In `main`, parse before anything else; a `UsageError` prints to stderr and exits `EXIT_USAGE`. For now every command except `Console` exits `EXIT_FAILED` with "not built yet" (replaced in Tasks 6 and 7). `Console` keeps today's path.
- [ ] **Step 6: Run** `cargo test -p sluice-daemon cli::` — PASS. Gate, then commit `feat(daemon): sluiced command line`.

### Task 2: Safe-location rule

**Files:**
- Create: `crates/sluice-daemon/src/installpath.rs`

**Interfaces:**
- Produces: `pub fn is_safe_location(exe: &Path, roots: &[PathBuf]) -> bool` (portable, pure) and, `cfg(windows)`, `pub fn install_roots() -> Vec<PathBuf>` reading `ProgramFiles`, `ProgramFiles(x86)` and `SystemRoot` from the environment, skipping unset ones.

- [ ] **Step 1: Write failing tests** (use `C:\Program Files` style roots passed in, so they run on Linux too): `inside_a_root_is_safe` (`C:\Program Files\Sluice\sluiced.exe`); `root_itself_is_not_a_binary` (`C:\Program Files`); `lookalike_prefix_is_refused` (`C:\Program Files Evil\sluiced.exe`); `parent_dir_escape_is_refused` (`C:\Program Files\..\Users\x\sluiced.exe`); `case_is_ignored` (`c:\program files\sluice\sluiced.exe`); `other_drive_is_refused` (`D:\Program Files\sluiced.exe`); `relative_path_is_refused`; `no_roots_means_nothing_is_safe`.
- [ ] **Step 2: Run** `cargo test -p sluice-daemon installpath::` — FAIL.
- [ ] **Step 3: Implement** by comparing normalised components, case-folded, rejecting any `..` or `.` component and any non-absolute path before comparing. Do not touch the file system (no `canonicalize`: it would follow links and fail for missing files).
- [ ] **Step 4: Run** — PASS. Gate, commit `feat(daemon): rule for where the service binary may live`.

### Task 3: Log file

**Files:**
- Create: `crates/sluice-daemon/src/logfile.rs`

**Interfaces:**
- Produces: `pub struct RotatingFile` implementing `std::io::Write`; `RotatingFile::open(path: PathBuf, cap: u64) -> RotatingFile` (never fails: an unusable file turns into a sink that discards writes and keeps retrying the open at the next size check); `pub const LOG_CAP: u64 = 5 * 1024 * 1024`.
- Rotation: when a write would pass `cap`, rename the file to `<name>.1` (replacing the old one) and start a new file. The size is tracked in memory, read from disk once at open.

- [ ] **Step 1: Write failing tests** in a unique temp folder: `appends_lines`; `rotates_at_the_cap` (cap 100, write 150 bytes in three lines, expect `.log` and `.log.1` both present, total at most about 2 × cap); `old_file_is_replaced_not_stacked` (rotate twice, only `.1` exists, no `.2`); `reopens_and_keeps_counting` (open an existing 90-byte file with cap 100, next write rotates); `unwritable_target_never_errors` (path inside a missing folder it cannot create, or a path that is a directory: `write` returns `Ok` and discards).
- [ ] **Step 2: Run** `cargo test -p sluice-daemon logfile::` — FAIL.
- [ ] **Step 3: Implement.** Create the parent folder on open if missing (ignore failure).
- [ ] **Step 4: Run** — PASS. Gate, commit `feat(daemon): size-capped log file`.

### Task 4: Data folder and its ACL

**Files:**
- Create: `crates/sluice-daemon/src/datadir.rs`
- Modify: `crates/sluice-daemon/src/history.rs` (remove `data_dir()` and `DATA_DIR_ENV`, call `datadir`), `crates/sluice-daemon/src/main.rs` (`mod datadir;`), `crates/sluice-daemon/Cargo.toml` (windows-sys features `Win32_Security`, `Win32_Security_Authorization`)

**Interfaces:**
- Produces:
  - `pub const DATA_DIR_ENV: &str = "SLUICE_DATA_DIR";`
  - `pub fn data_dir() -> PathBuf` (same rule as today: override, else `%ProgramData%\Sluice`, else `/var/lib/sluice`)
  - `pub fn is_default() -> bool` (true when the override is not set)
  - `pub fn log_path() -> PathBuf` (`<data_dir>\logs\sluiced.log`)
  - `cfg(windows)` `pub fn secure(dir: &Path) -> io::Result<()>`: create the folder if missing, then apply the protected DACL `D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)` to it and its contents.
  - `pub fn purge(dir: &Path) -> io::Result<()>`: remove the folder and everything in it; success if it is already gone.
- `History::open_default()` calls `datadir::secure` first when `is_default()`; on error it logs a warning and carries on.

- [ ] **Step 1: Write failing tests:** portable `override_wins_over_default` and `empty_override_is_ignored` (serialise env access with a mutex, as `history.rs` tests do if they exist); `purge_removes_folder_and_files`; `purge_missing_folder_is_ok`. Windows, skipped unless elevated: `secure_leaves_only_system_and_administrators` (temp folder with a file inside; after `secure`, read the DACL back with `GetNamedSecurityInfoW` and assert it is protected and holds exactly the SYSTEM and Administrators ACEs, with no Users or Authenticated Users); `secure_locks_an_existing_database_and_it_still_opens` (create `history.db` with `sluice_store::Store::open` first, call `secure`, reopen the store).
- [ ] **Step 2: Run** `cargo test -p sluice-daemon datadir::` — FAIL.
- [ ] **Step 3: Implement.** For `secure`, reuse the pattern in `crates/sluice-ipc/src/transport.rs` (`ConvertStringSecurityDescriptorToSecurityDescriptorW`, then take the DACL out of the descriptor and call `SetNamedSecurityInfoW` with `DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION`, so Windows pushes it to the files already inside). Free the descriptor with `LocalFree`. One small `unsafe` block per call, each with a comment.
- [ ] **Step 4: Run** `cargo test -p sluice-daemon` — PASS (all history tests still pass after the move). Gate, commit `feat(daemon): lock the data folder to SYSTEM and Administrators`.

### Task 5: Shutdown as an argument

**Files:**
- Modify: `crates/sluice-daemon/src/main.rs`

**Interfaces:**
- Produces: `async fn serve<S>(shutdown: S, on_ready: impl FnOnce()) -> Result<()> where S: Future<Output = Result<()>>`. `on_ready` runs once, after the pipe is bound and `platform()` succeeded, before the first tick. The console passes `shutdown_signal()` and `|| {}`.
- Behaviour must not change: same shutdown path, the open minute is still saved.

- [ ] **Step 1:** Change `serve` as above; `tokio::pin!(shutdown)` stays. Keep `shutdown_signal` for the console.
- [ ] **Step 2: Verify** `cargo test -p sluice-daemon` — PASS. By hand (elevated terminal): `cargo run -p sluice-daemon`, Ctrl+C, confirm "shutting down" and a clean exit as before.
- [ ] **Step 3:** Gate, commit `refactor(daemon): pass the shutdown signal to serve`.

### Task 6: Service management

**Files:**
- Create: `crates/sluice-daemon/src/service.rs` (`cfg(windows)`)
- Modify: `crates/sluice-daemon/Cargo.toml` (`windows-service = "0.8"` under `cfg(windows)`), root `Cargo.toml` (`windows-service` in `[workspace.dependencies]`), `crates/sluice-daemon/src/main.rs`

**Interfaces:**
- Consumes: `installpath::{is_safe_location, install_roots}`, `datadir::{secure, purge, data_dir}`, `cli::Command`, exit codes.
- Produces:
  - `pub const SERVICE_NAME: &str = "Sluice";`
  - `pub enum State { NotInstalled, Stopped, StartPending, Running, StopPending }` with `as_str()` returning `not_installed`, `stopped`, `start_pending`, `running`, `stop_pending`; `State::from_raw(windows_service::service::ServiceState) -> State` (Paused and the like map to the nearest of the five)
  - `pub fn status(name: &str) -> anyhow::Result<State>` (SCM connect and service open with query rights only)
  - `pub fn install(name: &str, exe: &Path, allow_any_path: bool) -> anyhow::Result<()>`
  - `pub fn uninstall(name: &str) -> anyhow::Result<()>`
  - `pub fn start(name: &str) -> anyhow::Result<()>`; `pub fn stop(name: &str) -> anyhow::Result<()>` (wait up to 15 s for the state, poll about every 200 ms)
  - `pub fn command_line(exe: &Path) -> String`: the quoted full path plus ` service`
  - `pub fn run(command: Command) -> u8`: runs a management command and returns its exit code. It checks `sluice_ipc::transport::is_elevated()` first for everything except `Status`, and returns `EXIT_NEEDS_ADMIN` with "Run this from an administrator terminal." on stderr. `Uninstall { purge_data: true }` calls `datadir::purge` only for the default folder, after the service is gone. `Status { json: true }` prints `{"state":"running"}`; text prints the state word.

- [ ] **Step 1: Write failing tests.** Pure: `command_line_quotes_a_path_with_spaces` (`C:\Program Files\Sluice\sluiced.exe` → `"C:\Program Files\Sluice\sluiced.exe" service`); `state_names`; `state_from_raw_maps_pending_states`; `install_refuses_an_unsafe_path` (`install("X", "C:\\Users\\x\\sluiced.exe", false)` fails with a message naming the allowed folders, before touching the SCM). Elevated, skipped otherwise, name `SluiceTest-<pid>`, exe `std::env::current_exe()` with `allow_any_path: true`, never started: `install_then_status_is_stopped`; `install_twice_repairs` (second call succeeds and the state is still `Stopped`); `uninstall_removes_it` (`status` → `NotInstalled`); `uninstall_when_missing_is_ok`; `start_and_stop_on_a_missing_service_fail_with_a_clear_message`; `stop_on_a_stopped_service_is_ok`. Always remove the test service at the end, also on failure.
- [ ] **Step 2: Run** `cargo test -p sluice-daemon service::` — FAIL.
- [ ] **Step 3: Implement** with the `windows-service` crate. Registration: `ServiceInfo` with own-process type, `ServiceStartType::AutoStart`, account `None` (LocalSystem), error control normal, display name and description per the spec; failure actions through the crate's `update_failure_actions` (restart after 5 s, 30 s, 60 s; reset period one day). `install` on an existing service opens it and calls `change_config` instead of failing. After a successful install, call `datadir::secure(&datadir::data_dir())` when `is_default()` and warn (do not fail) if it errors. `uninstall` stops a running service first, then deletes it; "marked for deletion" counts as success.
- [ ] **Step 4: Wire `main.rs`** (`#[cfg(windows)] mod service;`): `Install`, `Uninstall`, `Start`, `Stop`, `Status` call `service::run(command)` with `current_exe()` and exit with its code; on Linux they print "Windows only" and exit `EXIT_FAILED`.
- [ ] **Step 5: Run** `cargo test -p sluice-daemon service::` — PASS (elevated ones skip in an ordinary terminal). Gate, commit `feat(daemon): install, uninstall, start, stop and status`.

### Task 7: Running under the service manager

**Files:**
- Modify: `crates/sluice-daemon/src/service.rs`, `crates/sluice-daemon/src/main.rs`, `.github/workflows/ci.yml`
- Create: `crates/sluice-daemon/tests/service_lifecycle.rs`

**Interfaces:**
- Consumes: `serve(shutdown, on_ready)` (Task 5), `RotatingFile` (Task 3), `datadir::{log_path, secure}`.
- Produces: `pub fn run_as_service() -> u8` in `service.rs`, called for `Command::Service`. It sets up file logging, registers the service control handler and runs `serve`.
- Behaviour: StartPending, then Running from `on_ready`, then StopPending (wait hint 10 s) on Stop or Shutdown, then Stopped. A startup error is logged and reported as Stopped with service exit code 1. The control handler fires a one-shot that is the `shutdown` future.
- Logging: `Command::Service` installs a `tracing_subscriber` that writes to `Mutex<RotatingFile>` (`with_ansi(false)`) at `datadir::log_path()` with `LOG_CAP`; the console keeps stdout. The service name used by the dispatcher is `SERVICE_NAME`, or the value of `SLUICE_SERVICE_NAME` when set (administrators only can register services, so the override gives tests a name of their own).

- [ ] **Step 1: Write the failing integration test** `service_lifecycle.rs`. It runs only when elevated **and** `SLUICE_TEST_SERVICE=1` (it starts a real capture and takes the real pipe, so it must never run beside a real install on a dev machine). Using `env!("CARGO_BIN_EXE_sluiced")`: copy the exe to a temp folder, run `install --allow-any-path` with `SLUICE_SERVICE_NAME=SluiceTest` and `SLUICE_DATA_DIR` unset; `start`; poll `status --json` until `running` (10 s limit); connect with `sluice_ipc::client` and read one snapshot; `stop`; `status` is `stopped`; `<data>\logs\sluiced.log` exists and contains "sluiced starting"; `uninstall`. Cleanup in a drop guard.
- [ ] **Step 2: Run** `SLUICE_TEST_SERVICE=1 cargo test -p sluice-daemon --test service_lifecycle` from an elevated terminal — expect FAIL (service mode not built). Unelevated it must skip with a message.
- [ ] **Step 3: Implement** `run_as_service` with the crate's `define_windows_service!` and `service_dispatcher::start`. Build the runtime with `server::runtime()`.
- [ ] **Step 4: Run** the integration test elevated — PASS.
- [ ] **Step 5: CI.** Set `SLUICE_TEST_SERVICE: "1"` for the Windows test step in `.github/workflows/ci.yml`.
- [ ] **Step 6:** Gate, commit `feat(daemon): run as a Windows service`.

### Task 8: Docs and live check

**Files:**
- Modify: `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` (§9 last line before "Linux (later)" and the phase 6 row in §11: PR 1 done, pending the live check), `docs/superpowers/specs/2026-12-18-service-plumbing-design.md` (status line: implemented; record the live-check result under Open items), `CONTRIBUTING.md` only if it tells developers to start `sluiced` by hand and needs the new commands mentioned.

- [ ] **Step 1:** Make the doc edits. Semicolons are fine in specs, none in user-facing text.
- [ ] **Step 2: Live check** (elevated, with the user): copy the release build to `%ProgramFiles%\Sluice`, `sluiced install`, `sluiced start`, open the app, confirm data flows; reboot and confirm the service started on its own with no console window; kill the process and confirm it restarts within about 10 s; `sluiced stop`; `sluiced uninstall`; confirm `history.db` is still there. Record the outcome in the design doc.
- [ ] **Step 3:** Commit `docs: service plumbing status and live check`. Open the PR with title `feat: run sluiced as a Windows service`.
