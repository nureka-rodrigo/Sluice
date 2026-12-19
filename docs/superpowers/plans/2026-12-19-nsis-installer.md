# NSIS Installer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship `Sluice_<version>_x64-setup.exe`, a per-machine NSIS installer that installs the GUI, the service and the CLI, upgrades in place, uninstalls cleanly, and is tested for real in CI.

**Architecture:** The Tauri bundler builds the NSIS installer. `externalBin` ships `sluiced.exe` and `sluice.exe` next to the app. NSIS hooks call the existing `sluiced setup`, `stop` and `uninstall` commands, so nothing about the service is reimplemented. A PowerShell script, `scripts/installer-check.ps1`, installs, upgrades and uninstalls silently against the real Service Control Manager, and CI runs it.

**Tech Stack:** Tauri 2 bundler (NSIS), NSIS script macros, PowerShell, GitHub Actions. No Rust changes are expected and no new crates.

**Spec:** `docs/superpowers/specs/2026-12-19-nsis-installer-design.md`

## Global Constraints

- Per-machine install in `%ProgramFiles%\Sluice` only. A folder outside Program Files is refused before anything is copied.
- The installer never builds a command line from user input. Hook commands are fixed strings with the install folder in quotes.
- Service work goes only through `sluiced.exe setup`, `sluiced.exe stop` and `sluiced.exe uninstall [--purge-data]`. Exit codes: 0 ok, 1 failed, 2 usage, 3 needs administrator.
- `sluiced stop` fails when no service exists. `sluiced uninstall` succeeds when none exists. A hook must tolerate the first.
- History (`%ProgramData%\Sluice\history.db`) is kept on uninstall unless the user ticks the box in an interactive uninstall. A silent uninstall keeps it. The old uninstaller that runs during an upgrade removes the service but never the history. Hooks do not rely on the `/UPDATE` flag.
- Downgrades are refused (`allowDowngrades: false`). If `sluiced setup` fails after the files are copied, the files stay and the installer exits non-zero. Nothing is rolled back.
- Text the user reads (installer pages, hook messages, script messages) contains no semicolons.
- Scripts run in Windows PowerShell 5.1 and PowerShell 7. They never delete the user's history, and refuse to run if a Sluice service already exists unless `-Force` is given.
- Commit messages: a title and one short paragraph, no lists, no trailers. Branch `feat/nsis-installer`, never `main`.
- This machine cannot run the elevated check without a UAC prompt. Locally the executor builds the installer and reads the generated NSIS script. The elevated check runs in CI, or by the user in an administrator terminal. The daemon and GUI never elevate themselves, and the executor does not elevate silently.

## Review Focus

1. **Upgrade over a running service, from an older version to a newer one.** The running `sluiced.exe` is locked. After the upgrade the service is running and `history.db` is still there. Pinned by Task 2's upgrade check, which uses two real installers, and Task 4.
2. **A downgrade is refused** and the newer version keeps running. Pinned by Task 2's downgrade check and Task 3.
3. **A folder outside Program Files is refused** with nothing copied and no service registered, silent or not. Pinned by Task 2's refusal check and Task 4.
4. **Uninstall keeps history by default, and the upgrade path never purges it.** A silent uninstall keeps `history.db`. Pinned by Task 2's uninstall check and Task 5.
5. **A fresh install on a machine with no service does not abort** when the stop step finds nothing to stop. Pinned by Task 2's install check and Task 4.
6. **A failed `sluiced setup` makes the installer exit non-zero** and leaves the files in place so the app's Set up banner can recover. Pinned by Task 4.
7. **Installing over a machine that already ran portable first-run Setup** (service already registered at `%ProgramFiles%\Sluice\sluiced.exe`) works. Pinned by Task 4's reasoning and the upgrade check, which is the same state.

---

### Task 1: Spike what the default NSIS template allows

**Files:**
- Modify: `docs/superpowers/specs/2026-12-19-nsis-installer-design.md` (add a "Spike result" section)
- Create then delete: a throwaway `app/src-tauri/windows/hooks.nsh`, and temporary config edits (not committed)

**Interfaces:**
- Produces: written answers the later tasks rely on, in the design doc: (a) how to change the welcome page text, (b) the variable that says an uninstall is part of an upgrade (expected `$UpdateMode`), (c) the variable behind the "delete the application data" tick box (expected `$DeleteAppDataCheckboxState`) and how to relabel it, (d) whether `Abort` in `NSIS_HOOK_PREINSTALL` stops the install cleanly in silent mode and with what exit code, (e) the install folder variable and whether `/D=` is honoured, (f) where the Start menu shortcut and the uninstall registry key are written, and their names, (g) the path of the generated `.nsi` file, (h) what a newer installer does over an older install: whether it runs the old `uninstall.exe`, with which arguments, and which hooks fire, (i) what `allowDowngrades: false` does in a silent install and with what exit code, (j) whether the uninstall tick box is shown, and in what state, when the old uninstaller runs as part of an upgrade.

- [ ] **Step 1: Build a throwaway installer with the four hook macros defined as no-ops and `installMode: perMachine`.** Download of the NSIS toolchain by Tauri is small, so it may run by day.

Run: `pnpm --dir app tauri build --bundles nsis` (add `--no-bundle`-free flags as needed)
Expected: a `*-setup.exe` under `target/release/bundle/nsis/`, and the generated `installer.nsi` under `target/release/nsis/x64/`.

- [ ] **Step 2: Read the generated `installer.nsi` and answer (a) to (g) above.** For (a) and (c), check whether `bundle.windows.nsis.customLanguageFiles` can override the welcome text and the checkbox label. For (d), add `Abort` under a condition in `NSIS_HOOK_PREINSTALL`, rebuild, and read how the script reaches it (the installer cannot be run elevated here, so reason from the script). Record each answer with the line of the generated script that shows it.

- [ ] **Step 3: Decide hooks or template.** If (a), (c) or the folder check cannot be done with hooks and language files, record the ruling to use a copy of the default template as `bundle.windows.nsis.template` and say what it costs.

- [ ] **Step 4: Remove the throwaway files and commit only the design doc section.**

```bash
git add docs/superpowers/specs/2026-12-19-nsis-installer-design.md
git commit -m "docs: what the NSIS template allows"
```

---

### Task 2: The installer check (the failing test first)

**Files:**
- Create: `scripts/installer-check.ps1`

**Interfaces:**
- Produces: `scripts/installer-check.ps1 -OldSetup <path> -NewSetup <path> [-Force]`, where `-NewSetup` has a higher version than `-OldSetup`. Exit 0 when every check passes, non-zero with the failing check named otherwise. Tasks 3 to 5 make its checks pass. Task 6 runs it in CI.

The script runs these checks in order and prints one `PASS` or `FAIL` line each:

1. **Guards.** It must be elevated, or it exits 3 with a message. If a service named `Sluice` or a folder `%ProgramFiles%\Sluice` already exists and `-Force` is not given, it exits 3 and touches nothing.
2. **Refuses a folder outside Program Files.** Run the setup silently with `/S /D=<temp folder>` (the `/D=` argument is last and unquoted). Expect a non-zero exit, no service, and no `sluiced.exe` in that folder.
3. **Install** the old setup. `<setup> /S` exits 0. Then the service `Sluice` is `Running` with start type `Automatic`. The files `sluice-app.exe`, `sluiced.exe`, `sluice.exe` and `THIRD-PARTY-NOTICES.md` exist in `%ProgramFiles%\Sluice`. A `Sluice.lnk` exists somewhere under the all-users Start Menu. The registry key under `HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall` has a `DisplayName` of `Sluice`. The pipe `\\.\pipe\sluice` is listed (the daemon answers). `%ProgramData%\Sluice\history.db` exists within 30 seconds.
4. **Upgrade.** Note the service process id and the size of `history.db`. Run the new setup with `/S`. Expect exit 0, the service `Running` with a different process id, and `history.db` still present and not smaller.
5. **Downgrade refused.** Run the old setup with `/S` again. Expect a non-zero exit and the service still `Running` with the same process id as after step 4.
6. **Uninstall.** Run `%ProgramFiles%\Sluice\uninstall.exe /S`. The NSIS uninstaller copies itself and returns early, so poll for up to 60 seconds until the service is gone. Then expect no service, no `sluiced.exe` and no `sluice-app.exe`, the shortcut and the uninstall key gone, and `history.db` still present.

The script never deletes `history.db`. On failure it prints which check failed and leaves the machine as it is, with a hint to run `%ProgramFiles%\Sluice\sluiced.exe uninstall` from an administrator terminal.

- [ ] **Step 1: Write the script as above, with a small `Check` helper that prints `PASS name` or `FAIL name: reason` and counts failures, and exits non-zero at the end if any failed.**

- [ ] **Step 2: Run it unelevated to prove the guard.**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/installer-check.ps1 -Setup nothing.exe`
Expected: exit 3 and the message that it needs an administrator terminal.

- [ ] **Step 3: Run it for real against the Task 1 throwaway installer (or note that it cannot run here).** This is the RED: in CI, or in the user's administrator terminal, checks 2 to 5 fail because the installer has no hooks yet. Locally the executor records that this step needs the elevated run and moves on.

- [ ] **Step 4: Commit.**

```bash
git add scripts/installer-check.ps1
git commit -m "test(installer): a silent install, upgrade and uninstall check"
```

---

### Task 3: Bundle the three exes and build the installer

**Files:**
- Modify: `app/src-tauri/tauri.conf.json`
- Modify: `.gitignore` (add `app/src-tauri/binaries/`)
- Create: `scripts/build-installer.ps1`

**Interfaces:**
- Consumes: the release `sluiced.exe` and `sluice.exe` from `cargo build --release -p sluice-daemon -p sluice-cli`.
- Produces: `scripts/build-installer.ps1 [-Version <x.y.z>]`, which prints the full path of the setup file on its last line and exits 0. With `-Version` it passes `--config '{"version":"<x.y.z>"}'` to the Tauri build so a second, higher-versioned installer can be made, and copies the result to a name that includes the version so two builds do not overwrite each other. The setup file is named by Tauri, `Sluice_<version>_x64-setup.exe`, in `target/release/bundle/nsis/`.

Configuration in `tauri.conf.json` under `bundle`: `"targets": ["nsis"]`, `"externalBin": ["binaries/sluiced", "binaries/sluice"]`, and `"windows": { "nsis": { "installMode": "perMachine", "installerHooks": "./windows/hooks.nsh" } }` (plus whatever Task 1 found for the language file or template). Keep the existing `resources` and `icon` entries.

`build-installer.ps1`: run `cargo build --release --locked -p sluice-daemon -p sluice-cli`; create `app/src-tauri/binaries/`; copy `target/release/sluiced.exe` and `target/release/sluice.exe` there as `sluiced-x86_64-pc-windows-msvc.exe` and `sluice-x86_64-pc-windows-msvc.exe`; run `pnpm --dir app tauri build --bundles nsis`; print the path of the newest `*-setup.exe`. It fails with a clear message if a step fails.

- [ ] **Step 1: Make the config and script edits and add an empty `app/src-tauri/windows/hooks.nsh` with the four macros defined as no-ops.**

- [ ] **Step 2: Run the build script.**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-installer.ps1`
Expected: exit 0 and a path ending in `-setup.exe` that exists. A setup file around the size of the three exes plus the NSIS stub.

- [ ] **Step 3: Check the three exes are inside the setup file.** Use the NSIS or `7z`-style listing if available, or read the generated `installer.nsi` for the three `File` lines.
Expected: `sluice-app.exe`, `sluiced.exe` and `sluice.exe` are all installed to `$INSTDIR`.

- [ ] **Step 4: Run `cargo fmt --all --check`, the clippy line from CI and `pnpm --dir app build`.** Expected: unchanged and green, as no Rust or front-end code changed.

- [ ] **Step 5: Commit.**

```bash
git add .gitignore app/src-tauri/tauri.conf.json app/src-tauri/windows scripts/build-installer.ps1
git commit -m "build(installer): bundle the service and CLI into an NSIS installer"
```

---

### Task 4: Install and upgrade hooks

**Files:**
- Modify: `app/src-tauri/windows/hooks.nsh`

**Interfaces:**
- Consumes: the Task 1 findings for the folder variable and `Abort` behaviour. `sluiced.exe` next to the app, as installed by Task 3.
- Produces: the install and upgrade behaviour that Task 2's checks 2, 3 and 4 expect.

`NSIS_HOOK_PREINSTALL`:
- If `$INSTDIR` is not inside `$PROGRAMFILES64` (case-insensitive, and with a trailing separator so `Program Files Evil` does not match), show a message and `Abort`. Message: "Sluice must be installed in Program Files. The service runs with full system rights, so only administrators may change the folder it runs from." No semicolon.
- If `$INSTDIR\sluiced.exe` exists, run `"$INSTDIR\sluiced.exe" stop` and ignore its exit code. It fails harmlessly when no service exists.

`NSIS_HOOK_POSTINSTALL`:
- Run `"$INSTDIR\sluiced.exe" setup` and read its exit code. On non-zero, show "Sluice could not set up its background service (code N). Open an administrator terminal and run sluiced setup in the install folder to see why." and make the installer exit non-zero (in silent mode `SetErrorLevel` then `Quit`, or whatever Task 1 found works). On zero, continue.

- [ ] **Step 1: Implement the two macros.**

- [ ] **Step 2: Build and read the generated script.**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-installer.ps1`
Expected: exit 0, and the generated `installer.nsi` contains the folder check before the first `File` line and the `setup` call after the last.

- [ ] **Step 3: Run the installer check, checks 2 to 4.** Locally this needs an administrator terminal: the user runs `scripts/installer-check.ps1 -Setup <path>` there, or the executor pushes the branch and reads CI.
Expected: refusal, install and upgrade checks pass. Check 5 still fails until Task 5.

- [ ] **Step 4: Commit.**

```bash
git add app/src-tauri/windows/hooks.nsh
git commit -m "feat(installer): stop the service, refuse unsafe folders and set up the service"
```

---

### Task 5: Uninstall hooks and the wizard text

**Files:**
- Modify: `app/src-tauri/windows/hooks.nsh`
- Create (if Task 1 says so): a custom language file or the template copy under `app/src-tauri/windows/`
- Modify: `app/src-tauri/tauri.conf.json` (point at the language file or template)

**Interfaces:**
- Consumes: the Task 1 name for the delete-data checkbox variable and its state during an upgrade.
- Produces: the uninstall behaviour Task 2's check 5 expects, and the welcome and checkbox wording.

`NSIS_HOOK_PREUNINSTALL`:
- Run `"$INSTDIR\sluiced.exe" stop`, ignoring the exit code.
- Run `"$INSTDIR\sluiced.exe" uninstall`, or `uninstall --purge-data` only when the delete-data checkbox is ticked and the run is not silent. On an upgrade the box is not shown and stays unticked, so history is kept (Task 1 confirms this, and if the template differs, add an explicit test for the upgrade flag it uses). Non-zero exits show "Sluice could not remove its background service (code N). Run sluiced uninstall from an administrator terminal." and the uninstall carries on, so the files are still removed.

Wizard text (by the route Task 1 chose):
- Welcome page: "Sluice needs administrator rights once. It installs a small background service that can see which app is using the network. The Sluice window itself never runs as administrator."
- The delete-data tick box is relabelled "Also delete my history".

- [ ] **Step 1: Implement the macro and the text.**

- [ ] **Step 2: Build and read the generated script.**
Expected: the `uninstall --purge-data` call is guarded by both the checkbox variable and the not-silent test.

- [ ] **Step 3: Run the full installer check in an administrator terminal or CI.**
Expected: every check passes, including check 5, and `history.db` is still there after the silent uninstall.

- [ ] **Step 4: Commit.**

```bash
git add app/src-tauri
git commit -m "feat(installer): remove the service on uninstall and keep history by default"
```

---

### Task 6: CI, docs and the full gate

**Files:**
- Modify: `.github/workflows/ci.yml`
- Modify: `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`
- Modify: `docs/superpowers/specs/2026-12-19-nsis-installer-design.md` (status line)

**Interfaces:**
- Consumes: `scripts/build-installer.ps1` and `scripts/installer-check.ps1`.

CI: add a job `installer` on `windows-latest` with the same checkout, Rust, cache, pnpm and Node steps as the `windows` job, then `pnpm install --frozen-lockfile`, then run `scripts/build-installer.ps1` for the old setup and `scripts/build-installer.ps1 -Version <patch + 1>` for the new one, capture the last line of each as its setup path, and run `scripts/installer-check.ps1 -OldSetup <old> -NewSetup <new>`. It runs on every pull request. Add `installer` to the `needs` list of `ci-ok`.

Docs: in the v1 design §9, change "One UAC prompt, when the user clicks Install" to say the prompt comes when setup starts, and update the phase 6 row to say PR 4 is built and pending a live check. In the installer design, add the sentence that the CI check passed.

- [ ] **Step 1: Make the three edits.**

- [ ] **Step 2: Run the local gate.**

Run: `cargo fmt --all --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace; pnpm --dir app test; pnpm --dir app build`
Expected: all green, unchanged from `main`.

- [ ] **Step 3: Commit.**

```bash
git add .github/workflows/ci.yml docs
git commit -m "ci: install, upgrade and uninstall the NSIS installer for real"
```

- [ ] **Step 4: Open the PR (after the final review and the user's yes) and watch the `installer` job.** The PR body is one paragraph and says what was not verified: the wizard's look, the real UAC prompt, SmartScreen on an unsigned file, Windows 10, and whether Windows search finds the Start menu entry.
