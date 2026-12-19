# NSIS installer design

Date: 2026-12-19. Status: built on `feat/nsis-installer`, pending CI and a live check. Approach approved by the user (NSIS only for this PR, MSI later). Gaps found by a fresh read of the design are settled in the sections below. Phase 6, PR 4. It implements section 9 of the v1 design (`2026-12-16-sluice-v1-design.md`) and builds on the service commands from PR 1 (`2026-12-18-service-plumbing-design.md`) and PR 2 (`2026-12-19-first-run-setup-design.md`).

## Intent

People install Sluice like any Windows app: a setup wizard, one UAC prompt, an entry in the Start menu that Windows search finds, an entry in Installed apps, and an uninstaller that leaves nothing running. Nobody should have to run `sluiced` commands or hunt for a folder of exe files.

## Goals

- One file, `Sluice_<version>_x64-setup.exe`, that installs the GUI, the background service and the `sluice` CLI per machine, and starts the service.
- A welcome page that says in plain words why administrator rights are needed.
- Upgrade in place: installing a newer version over an older one keeps the history and ends with the service running.
- Refuse a downgrade: an older Sluice cannot open a history database written by a newer one.
- Uninstall removes the service and the files. It keeps the history unless the user ticks a box.
- Everything the installer does to the service goes through the existing `sluiced` commands, so there is one implementation of "install the service".
- A silent mode (`/S`) that CI uses to test install, upgrade and uninstall for real.

## Non-goals

- An MSI, which comes later if wanted.
- The portable ZIP, code signing, checksums and the release workflow. They belong to PR 5. Until then the installer is unsigned and Windows SmartScreen will warn.
- The WinDivert driver component, a language picker, per-user installs, Windows on ARM, and adding `sluice` to the PATH.
- "Start with Windows" in the installer. The Settings screen has the sign-in switch, off by default. The service itself already starts at boot.
- Updating the app from inside the app.

## Anti-goals

- An installer that leaves the service pointing at a folder a normal user can write to. The service runs as LocalSystem, so whoever can replace its exe owns the machine.
- An upgrade that fails halfway because the running service locks `sluiced.exe`.
- An uninstall that silently deletes the user's history.

## Behaviour

**Install.**
1. Windows asks for administrator rights when the setup file starts (the one UAC prompt). The design in section 9 said "when the user clicks Install", but an NSIS per-machine installer elevates at launch, so the prompt comes first and the welcome page follows. Section 9 is updated to say so.
2. Welcome page text: "Sluice needs administrator rights once. It installs a small background service that can see which app is using the network. The Sluice window itself never runs as administrator." No semicolons.
3. The install folder defaults to `C:\Program Files\Sluice`. If the user picks a folder outside Program Files, setup stops before copying anything with a message that explains it must be in Program Files so that only administrators can change what the service runs. This is a security rule, not a preference.
4. Files go to the install folder: `sluice-app.exe`, `sluiced.exe`, `sluice.exe` and `THIRD-PARTY-NOTICES.md`.
5. A Start menu shortcut named Sluice and an Installed apps entry with an uninstaller are created. These are what make Sluice findable in Windows search. Tauri's installer already does both.
6. After the files are copied, setup runs `sluiced.exe setup`. The exe is already in Program Files, so setup registers the service in place (automatic start, restart on failure) and starts it. If that fails, setup shows the exit code and the command to try by hand, and exits with a non-zero code so a silent install notices.

**Upgrade** (an older Sluice is installed).
- An interactive upgrade runs the old version's uninstaller first (a silent or passive one overwrites the files in place, because NSIS skips the reinstall page), so an upgrade removes the service and registers it again. It does not rely on the `/UPDATE` flag, which Tauri passes only when the Tauri updater runs the installer (the spike confirms the real flow). The old uninstaller stops and removes the service, the new setup copies the files, and `sluiced.exe setup` registers and starts the service again.
- History is only purged if the user ticks the box on the old uninstaller's page in an interactive upgrade. It is purged only when a person ticks the box in an interactive uninstall.
- If the Sluice window is open, Tauri's installer asks the user to close it.

**Downgrade** (a newer Sluice is installed). Refused, with `bundle.windows.allowDowngrades` set to false, and the message says to uninstall first. Without this an older `sluiced` fails on the newer history schema, setup fails, and the user is left with no running service.

**If `sluiced setup` fails** after the files are copied, they stay, with the Start menu entry and the uninstaller. The installer shows the exit code and exits non-zero. The Set up and Start banner in the app can then recover, so nothing is rolled back.

**Uninstall** (from Installed apps, or the uninstaller).
- Stops and removes the service with `sluiced.exe stop` and `sluiced.exe uninstall`, then removes the files and shortcuts.
- Tauri's uninstaller already has a "delete the application data" tick box, unticked by default. It is relabelled "Also delete my history and settings" and, when ticked, runs `sluiced.exe uninstall --purge-data`.
- A silent uninstall (`/S`) keeps the history, unless `/DELETEAPPDATA` is passed, which also ticks the box.
- The old uninstaller that runs during an upgrade removes the service but never the history, because the tick box is not shown and stays unticked on that path.

## How

- **Tooling:** the Tauri bundler with `bundle.targets: ["nsis"]`, `bundle.windows.nsis.installMode: "perMachine"`, and `installerHooks` pointing at `app/src-tauri/windows/hooks.nsh`. The hook macros are `NSIS_HOOK_PREINSTALL` (folder check, stop the service), `NSIS_HOOK_POSTINSTALL` (`setup`), `NSIS_HOOK_PREUNINSTALL` (stop, `uninstall`, optional purge) and `NSIS_HOOK_POSTUNINSTALL`.
- **Shipping the other exes:** `bundle.externalBin` lists `binaries/sluiced` and `binaries/sluice`. Tauri needs each named with the target triple (`sluiced-x86_64-pc-windows-msvc.exe`) and installs it next to the app as `sluiced.exe`, which is where the GUI already looks for it. The `binaries/` folder is git-ignored and filled by the build script.
- **Build script:** `scripts/build-installer.ps1` builds the release `sluiced` and `sluice`, copies them into `binaries/` with the triple suffix, then runs `pnpm tauri build --bundles nsis`. It prints the path of the setup file. The version comes from the existing release-please files, so nothing new has to be kept in step.
- **Command lines:** hook commands are fixed strings with the install folder in quotes. No user input reaches a command line.
- **Welcome text, the relabelled box and the folder check** depend on what the default Tauri NSIS template lets a hook or a language override change. The first task of the plan is a spike that settles this. If a hook cannot do it, the fallback is a copy of the default template as `bundle.windows.nsis.template`, which is more to maintain but does the same thing.
- **CI:** a new Windows job in `ci.yml` (the runner is already elevated) builds two installers, the current version and one with a higher patch version (the Tauri `--config` flag overrides the version), and runs `scripts/installer-check.ps1` with `/S`. It installs the older one and checks the service is running, the files, the Start menu shortcut and the Installed apps entry exist, and the daemon answers on its pipe. It installs the newer one over it and checks the service is running again and `history.db` is kept. It tries the older one again and expects a refusal with the newer one still running. Then it uninstalls and checks no service, no files, and `history.db` still there. The same script is what a person runs by hand.
- **When CI runs it:** on every pull request, as a required part of "CI OK". A broken installer is a broken release, the repo is public so the minutes are free, and the job runs beside the others.

## Approaches considered

- **A. Tauri NSIS with hooks (chosen).** Least code. It reuses the `sluiced` commands, Tauri's own shortcuts, uninstaller and Installed apps entry, and has a proven silent mode. The cost is limits on custom pages, which the spike checks.
- **B. A full custom NSIS template.** Total control of every page. It means maintaining a fork of Tauri's template on every Tauri upgrade, so it is the fallback only.
- **C. MSI first.** Suits IT deployment, but custom steps need WiX custom actions and the wizard pages are hard to change. Deferred as agreed.

## Tests

- The CI installer check above: install, upgrade, refused downgrade, uninstall, each against the real Windows Service Control Manager.
- A folder outside Program Files is refused. This is checked by running the installer silently with `/D=` set to a temporary folder and expecting a non-zero exit and nothing installed.
- A silent uninstall keeps `history.db`. A second run through `sluiced uninstall --purge-data` is already covered by the lifecycle tests from PR 1.
- The build script is checked by CI producing the file at the expected path.

## What cannot be verified in CI

- The look of the wizard, including the welcome text and the relabelled box.
- The real UAC prompt and the SmartScreen warning on an unsigned file.
- Windows 10, and a machine that had the portable first-run setup applied before the installer.
- That the Start menu entry is found by Windows search, which needs a person.

## Left to the builder

- The exact NSIS macros, the registry values and the installer's file name, once the spike shows what the template allows.
- The wording of the error messages. They name the problem and the command to try, and use no semicolons.

## Spike result

Found by building a throwaway installer and reading the script Tauri generates (`target/release/nsis/x64/installer.nsi` and its `pages\reinstall.nsh`), 2026-12-19. Hooks are enough. No template copy is needed.

- **Welcome text.** `hooks.nsh` is included at the top of the script, before the wizard pages, so a top-level `!define MUI_WELCOMEPAGE_TEXT` there sets the page text.
- **Install folder.** The variable is `$INSTDIR`. It defaults to `$PROGRAMFILES64\Sluice` for a per-machine install, and `/D=` is honoured. The template defines no `.onVerifyInstDir`, so `hooks.nsh` can define one to grey out Next on the folder page for a folder outside Program Files. That check never runs in a silent install, so `NSIS_HOOK_PREINSTALL` repeats it. `Abort` there ends the install with NSIS exit code 2, and `WriteErrorToConsole` prints the reason in silent mode.
- **Shortcut and registry.** The shortcut is `$SMPROGRAMS\Sluice.lnk` in the all-users Start menu root. The uninstall entry is `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\Sluice`, with `DisplayName` `Sluice` and `DisplayVersion`.
- **The history box.** `$DeleteAppDataCheckboxState` is set by the tick box, or by the `/DELETEAPPDATA` flag, which works in a silent uninstall. Its label is the language string `deleteAppData`. Changing it needs `bundle.windows.nsis.customLanguageFiles` pointing at a copy of Tauri's `English.nsh` with that string changed. Ticking it also removes the app's own data under `%APPDATA%` and `%LOCALAPPDATA%` (the window's saved settings), so the label is "Also delete my history and settings". A silent uninstall keeps both unless `/DELETEAPPDATA` is passed.
- **`/UPDATE`.** `$UpdateMode` is set only by `/UPDATE`, which the Tauri updater passes. The template adds it to the old uninstaller only when `$UpdateMode` is already 1. Hooks guard on it anyway, as it costs nothing, but never depend on it.
- **Upgrade, interactive.** A reinstall page appears when an older version is found. The default choice, "Uninstall before installing", runs the old `uninstall.exe` with `_?=<folder>` (and `/P` when passive), which shows the uninstaller's own confirmation page, including the history box. The other choice overwrites the files without running the old uninstaller. The hooks handle both: stop the service before files are replaced, and register it again after.
- **Upgrade, silent.** It is not clear from the script whether the reinstall page's leave function runs in a silent install. If it does not, a silent upgrade overwrites files and no old uninstaller runs. The CI check with two real installers will show which, and the hooks are correct either way.
- **Downgrade.** With `allowDowngrades: false`, `.onInit` aborts a silent, passive or update-mode downgrade with the message "Downgrades are disabled for this installer". Interactively the "don't uninstall" choice is disabled, so the user must uninstall first.
- **WebView2.** If the WebView2 runtime is missing, the installer downloads its bootstrapper at install time, so that case needs internet. Windows 11 and up-to-date Windows 10 already have it.
