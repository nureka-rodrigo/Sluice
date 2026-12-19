# First-run setup and service status: design

Date: 2026-12-19. Status: approved, built and live-checked (PR 2 of phase 6, PR #26). The user approved the `sluiced setup` approach (below). The state names, banner copy, exit-code handling and the test hook are my calls, marked as such.
Parent spec: `2026-12-16-sluice-v1-design.md` §9 (in-app behaviour, portable ZIP), §8.2 (banner). Builds on `2026-12-18-service-plumbing-design.md` (the `sluiced install | uninstall | start | stop | status` commands).

## Intent

A person who has just unzipped or installed Sluice sees a window with no data. The GUI should say why in plain words, tell apart "service missing" from "installed but stopped", and fix either with one click and one UAC prompt. The GUI never elevates itself and never prompts without a click.

## Goals

- The GUI knows the service state without admin rights: `not_installed`, `stopped`, `starting`, `running`, `stopping`.
- The banner shows the state and, where it applies, one button: **Set up** (missing) or **Start** (stopped). It keeps recovering by itself on the existing 2 s retry once the service is up.
- Set up works from anywhere the app runs, including a portable ZIP unpacked in a user-writable folder, with one UAC prompt.
- Declining or failing UAC leaves the app usable and explains what is missing, with the button still there.

## Non-goals

- Settings screen, Repair and Uninstall buttons (PR 3). The installer and the portable ZIP packaging (PR 4).
- A limited mode with its own data source. The spec's "connections list and totals without admin" would need a second, unprivileged reader in the GUI. For v1 the limited mode is the explanation plus the existing empty screens. Left for after v1 if wanted.
- Auto-starting the GUI, tray, Linux.

## Anti-goals

- Silent elevation, or elevation at every launch.
- The service ever running a binary from a folder ordinary users can write to.
- The GUI process running elevated.

## Approaches

1. **`sluiced setup` copies itself, then installs (chosen).** One elevated command: if `sluiced.exe` is not already under Program Files, copy it to `%ProgramFiles%\Sluice\`, then install and start the service from there. The GUI runs it with the `runas` verb. Works for the portable ZIP and for developers, keeps the safe-location rule from PR 1 intact, and doubles as a repair and upgrade path.
2. **Refuse outside Program Files.** "Set up" only works after the installer has put the exe there. Simplest, but the portable ZIP's first-run screen from the spec could never work.
3. **Install from the unpacked folder with `--allow-any-path`.** Rejected: the service runs as SYSTEM, so any user who can write to that folder could replace the exe and get SYSTEM.

## Design

**Service state in the GUI.** A new `service_state` command in the Tauri backend asks the Service Control Manager directly (query rights only, no admin), the same states as `sluiced status`. The GUI polls it while the daemon is not connected. The state names follow `sluiced status --json`, except `starting` and `stopping` for `start_pending` and `stop_pending`, and an extra `unknown` for a state that could not be read. My call: a small direct query in the app crate, not spawning `sluiced status` every 2 s, so it works when `sluiced.exe` cannot be found.

**`sluiced setup`.** New command, exit codes as in PR 1 (0 ok, 1 failed, 2 usage, 3 needs administrator rights).
- Source is the running exe, opened so nobody else can write, rename or delete it while it is copied, and checked to be the file mapped into the process. Windows does allow renaming a running exe, so the check is needed: without it someone who can write the folder could swap the file after the prompt. This does not cover a DLL planted beside the exe, which the elevated process would load (an exposure shared with any installer run from a folder others can write).
- If the source is already in a safe location, skip the copy.
- Otherwise the destination is `%ProgramFiles%\Sluice\sluiced.exe`. If the service already exists, stop it first, wait out pending states, then copy over the old file, so Set up also upgrades. Program Files is writable only by administrators, so a pre-existing `Sluice` folder there needs no ownership check.
- Then install (which already repairs an existing registration), then start, then wait for running.
- Test hook, my call: `--allow-any-path` also accepts `--dir <path>` as the destination, so CI can run the whole path against a temp folder. It is refused without `--allow-any-path`.

**Elevating from the GUI.** `setup_service` and `start_service` commands call `ShellExecuteExW` with `runas`, wait for the process and map the result: exit 0 is done, `ERROR_CANCELLED` (1223) is "cancelled", anything else is "failed". The exe to run is `sluiced.exe` next to the GUI exe for Set up, and the registered binary path from the service configuration for Start. The arguments are fixed (`setup`, `start`), never built from user input. While it runs, the button is disabled and shows progress.

**Banner (my copy, no semicolons).**
- Missing: "Sluice needs its background service to see per-app traffic. Windows will ask for administrator rights once to install it." Button: Set up.
- Stopped: "The Sluice service is installed but stopped." Button: Start.
- Starting or stopping: "The Sluice service is starting." with no button. Running but not yet connected: "Connecting to the Sluice service."
- After cancel: "Setup was cancelled. Sluice cannot show live traffic without it." After failure: "Setup failed" with the exit code and a pointer to run `sluiced setup` from an administrator terminal to see why (a process started with `runas` cannot hand back its output). The button stays.
- Version mismatch keeps its current text. Repair comes with PR 3.
- `sluiced.exe` missing next to the app: "Sluice cannot find sluiced.exe next to the app." No button.

## Testing

- Unit (Rust): state mapping from SCM values, the exit-result mapping (0, 1223, other), the `setup` argument parsing including `--dir` needing `--allow-any-path`, the destination choice (already safe means no copy).
- Unit (TypeScript): the banner chooser, from daemon status and service state to text and button, one case per state above.
- Elevated, run on CI: `sluiced setup --allow-any-path --dir <temp>` from a copied exe: the file lands in the temp folder, the service is registered from it, starts, serves one snapshot, and stops. Setup twice. Setup over a running service.
- Live check, by hand, elevated: unpack the release GUI and `sluiced.exe` in a normal folder, click Set up, accept UAC, watch the banner clear and data flow, then stop the service and click Start. Also decline UAC once. Not possible in an unelevated session.

## Left to the builder

- Wait hints and polling intervals, the progress wording, and where the banner state logic lives in the frontend.
- Whether `service_state` shares code with the daemon crate or stays separate.

## Open items

- Live check: done on 2026-12-19 on Windows 11 with the release build, run from a normal folder (Downloads). The banner offered Set up. Declining UAC showed the cancelled text and kept the button. Accepting copied `sluiced.exe` over the old one in Program Files, registered it as LocalSystem with automatic start and the restart actions, and the banner cleared with live data. The Program Files folder was writable only by administrators. After `sluiced stop` the banner offered Start, and Start brought the data back.
- A start whose registered exe is gone offers Set up, since Set up re-copies and re-registers (found in review).
- Not done: the `/DEPENDENTLOADFLAG` link option that would stop the elevated exe loading DLLs from its own folder.
- Windows 10 not checked.
