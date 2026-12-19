# Service plumbing: design

Date: 2026-12-18. Status: approved, built and live-checked (PR 1 of phase 6, PR #24). The user chose approach 1 (below). The service account, start type, data-folder rule and the `uninstall` default are my calls, marked as such.
Parent spec: `2026-12-16-sluice-v1-design.md` §9 (installation), §11 (phase 6). Builds on `2026-12-18-history-design.md` (data folder, database).

## Intent

Phase 6 is the last gate before the v1 release. Its first piece turns `sluiced` from a console program into a Windows service that one command can register, start, stop and remove. The installer (PR 4), the first-run screen (PR 2) and Repair in Settings (PR 3) all call those commands, so the logic exists once and is tested once.

Audience: standard PC users (§2). They never see these commands. They see "Set up", one UAC prompt, and a service that is simply there after a reboot.

## Goals

- `sluiced` runs under the Service Control Manager (SCM): it answers the start handshake, stops cleanly on a stop request or system shutdown (the open minute is saved, as on Ctrl+C), and restarts itself after a crash.
- `sluiced install | uninstall | start | stop | status` manage the service. They are scriptable: exit codes are stable and `status --json` exists, so the GUI can drive them.
- The data folder holds history and logs and is readable only by SYSTEM and Administrators.
- A service has no console, so it logs to a file.
- Running `sluiced` with no arguments still works as today, an elevated console program. `scripts/dev.ps1` is untouched.

## Non-goals

- Bundling `sluiced` in the installer, the wizard, the portable ZIP and its first-run copy step (PR 4 and PR 2).
- The GUI banner states, "Set up" and "Start" buttons (PR 2) and the Settings screen (PR 3).
- A restricted service account, delayed start, or letting standard users start and stop the service without UAC.
- Linux (systemd units come with the Linux work). The new code is `cfg(windows)`; Linux still builds.
- Event Log integration and log shipping.

## Anti-goals

- A service that runs from a folder a standard user can write to. That hands those users SYSTEM.
- A silent elevation prompt, or any elevation by the daemon itself (§9).
- Adding to the idle footprint (<30 MB RAM, <1% CPU) or to the capture path.
- A stop that loses the minute in progress, or hangs past the SCM's patience.
- Registration that breaks on a second run. Repair is the same command.

## Constraints

- Commands that change the service need administrator rights and say so plainly when run without. `status` does not (the default service security lets authenticated users read the state).
- One service, named `Sluice`. The name is a parameter in the code so tests can use their own and never touch a real install.
- The pipe, its DACL and the client owner check stay as they are: the service is LocalSystem, the pipe owner is Administrators (`transport.rs`).
- `unsafe` stays in thin commented wrappers (spec §7). The service handshake uses the `windows-service` crate instead of hand-written FFI. The ACL work reuses the SDDL pattern already in `sluice-ipc/src/transport.rs`.
- Tests that need administrator rights skip when unelevated and run for real on CI (§13).

## Approaches considered

1. **`sluiced` registers itself (chosen).** The subcommands live in the daemon, built on `windows-service`. One code path for installer, first-run and Repair, and the binary always knows its own path.
2. sc.exe or PowerShell scripts called by the installer. No Rust, but no service handshake, and the portable ZIP, Repair and the installer would each carry their own copy of the logic.
3. Installer-only registration (NSIS hooks). Cheapest for the installer, but the ZIP and Repair would need a second implementation.

Dependency (my call): `windows-service` 0.8 rather than hand-written `StartServiceCtrlDispatcherW` FFI. A small, widely used crate, and it keeps the new `unsafe` out of our code.

## Design

### Command line

`sluiced` with no arguments runs as a console program, as today. Arguments are parsed by hand (five fixed words, no clap in the daemon).

| Command | Needs admin | What it does |
|---|---|---|
| `sluiced install` | yes | Registers the service, or updates an existing registration (Repair). Sets the data-folder ACL. Does not start it |
| `sluiced uninstall [--purge-data]` | yes | Stops the service if running, removes it. History is kept unless `--purge-data` is given (my call) |
| `sluiced start` / `stop` | yes | Start, or stop and wait for it to be gone. Both succeed if already in that state |
| `sluiced status [--json]` | no | `not_installed`, `stopped`, `start_pending`, `running`, `stop_pending`. JSON: `{"state":"running"}` |
| `sluiced service` | n/a | Internal entry point. Only the SCM runs it, from the registered command line |

Exit codes: `0` done, `1` failed (the reason goes to stderr), `2` bad arguments, `3` needs administrator rights. The GUI elevates the command itself (PR 2) and reads this code.

### Registration

- Name `Sluice`, display name "Sluice network monitor", a one-line description, own process, start type **automatic** (not delayed, so boot traffic is counted) and account **LocalSystem** (my call: ETW and the existing pipe owner check already assume it; a restricted account is later hardening).
- The binary path is the quoted full path of the running exe followed by ` service`.
- **Failure actions:** restart after 5 s, 30 s, then 60 s; the counter resets after a day (my call). A crash is not left as a dead service.
- **Safe location rule (my call, security):** `install` refuses unless the exe sits under `%ProgramFiles%` or `%ProgramFiles(x86)%`, which are writable only by administrators. The Windows folder is not accepted: parts of it (Tracing, Temp, Tasks) let ordinary users write. A Program Files subfolder with weak permissions would still pass, since the check reads the path and not the permissions. A copy in Downloads or `target\debug` would let any local user swap the binary and run code as SYSTEM. The portable first-run (PR 2) copies `sluiced.exe` into Program Files first, then installs it. `--allow-any-path` skips the rule for developers, prints a warning, and is not offered by the GUI.
- Running `install` on an existing service changes its configuration in place (path, account, failure actions) and leaves its state alone.

### Running as a service

- `service` hands control to the SCM dispatcher. A control handler accepts Stop and Shutdown.
- The state goes StartPending, then Running **after** the pipe is bound and the capture session is up (so "running" never means "not yet listening"), then StopPending with a 10 s wait hint, then Stopped.
- `serve()` takes its shutdown signal as an argument. The console passes the existing Ctrl+C future; the service passes a one-shot fired by the control handler. The shutdown path, which saves the minute in progress, is the same code for both.
- If startup fails (pipe taken, ETW refused), the error is logged, the service reports Stopped with a non-zero service exit code, and the failure actions apply.

### Data folder

- A new `datadir` module owns the folder: the path rule moves out of `history.rs`, and `SLUICE_DATA_DIR` still overrides it. The override is a developer setting, so its ACL is left alone.
- At every daemon start, for the default folder: create it if needed, then apply a protected DACL `D:PAI(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)` (SYSTEM and Administrators, full, inherited by children). Applying to an existing folder updates the files in it, so a database made before this change is locked too. Doing it on every start makes `install`, the portable path and Repair behave alike.
- `ProgramData` lets any user create folders, so a user could make `Sluice` first and keep owning it. An existing folder is therefore trusted only if it is a real folder owned by SYSTEM or Administrators. Anything else (a file, a link or junction, a folder another user owns) is renamed to `Sluice.untrusted-<unix seconds>` next to it, not deleted, and a new folder is created. The new folder gets its owner (Administrators) and protected DACL in the creating call itself, so there is no window with open permissions. A trusted folder only gets the DACL applied again.
- If the standard folder cannot be locked down, the daemon runs without history, and the service logs nowhere, instead of using a folder others may control. It rotates and deletes log files as SYSTEM, so a user-controlled folder would be an escalation route. An override folder (`SLUICE_DATA_DIR`) is created as it is.

### Logging

- A console run logs to stdout as today. A service run logs to `<data folder>\logs\sluiced.log`.
- The file is capped (5 MB): at the cap it is renamed to `sluiced.log.1`, replacing the old one, and a new file starts. At most about 10 MB on disk. Opened and rotated once at startup and on each size check, not per line (my call; the exact cadence is left to the builder).
- Logs still name request kinds only, never content (§6.4).

### Code layout

In `crates/sluice-daemon/src`, all `cfg(windows)` except where noted: `cli.rs` (argument parsing, portable and unit-tested), `service.rs` (SCM calls: install, uninstall, start, stop, status, dispatcher), `datadir.rs` (path, ACL), `logfile.rs` (capped file writer, portable). `main.rs` picks console or service mode. Linux builds keep the console mode only.

## Testing

- Unit: argument parsing, the safe-location rule (including case, `..`, and a Program Files lookalike such as `C:\Program Files Evil\`), state mapping from SCM values, the ACL SDDL string, log rotation.
- Elevated, skipped when unelevated, run on CI: install, status, start, stop, uninstall against a test service name, with the real binary copied under a temp path and `--allow-any-path`; `install` twice; the data-folder ACL read back; a stop request saving the minute in progress.
- Live check, by hand, elevated: install the real service from Program Files, reboot, confirm the GUI connects with no console window and history survives; kill the process and see it come back.

## Left to the builder

- Exact message texts and the wait hints and polling intervals for start and stop.
- Rotation cadence and the log line format.
- Whether `status --json` also carries the exe path and the service's process id.

## Open items

- Elevated live check of the whole chain: done on 2026-12-19 on Windows 11 with the release build. The service installed from Program Files as LocalSystem with automatic start and the 5 s, 30 s and 60 s restart actions. The data folder was locked to a normal user. `sluice top` and the GUI read live data over the pipe as a normal user. After a reboot the service was running in session 0 with no console window, and History still showed the earlier days. Killing the process twice restarted it after 5 s and then 30 s. `stop` and `uninstall` left no service and no process, and kept `history.db`. The elevated tests (`service::tests`, `datadir::tests::acl`, `tests/service_lifecycle.rs`) skip in an unelevated dev session and run on CI, which is elevated.
- Changed after the whole-branch review: `install` opens the service with SERVICE_START as well (restart actions need it), Repair sets the account to LocalSystem, stop, start and uninstall wait out a pending start or stop, `%SystemRoot%` is not an install root, and the data folder rule above.
- Built differently from the first draft: the `windows-service` crate quotes the registered command line itself, so there is no own quoting helper, and the log file and data-folder lock start inside the service thread, so a console run of `sluiced service` never touches the data folder.
- The portable first-run copy into Program Files (PR 2) and the installer's own copy (PR 4) must meet the safe-location rule.
- Letting standard users start and stop the service without UAC would need a service DACL change. Not planned.
