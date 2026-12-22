# Settings screen: design

Date: 2026-12-19. Status: approved in conversation, short design (PR 3 of phase 6). The user approved the four-card layout and showing retention read-only. The registry key, the confirmation wording and the elevated command list are my calls, marked as such.
Parent spec: `2026-12-16-sluice-v1-design.md` §8.1 (Settings), §9 (in-app behaviour), §10 (retention). Builds on `2026-12-19-first-run-setup-design.md` (the banner, the elevated launcher) and `2026-12-18-service-plumbing-design.md` (the service commands).

## Intent

A gamer who has just run Set up wants one place to check on Sluice and to change the few things that are theirs to change, including fixing or removing the service, without a terminal. Every action that needs administrator rights asks for it with one UAC prompt, started by a click.

## Goals

- A **Settings** destination in the drawer, with four cards. Cards stack in one column, each the full width *(user decision, 2026-12-22)*.
  - **Service:** the state, and the actions that fit it: Repair, Start, Stop, Uninstall, each with its own UAC prompt.
  - **Appearance:** theme as Follow Windows, Light or Dark, and speed units as bits per second (the default) or bytes per second.
  - **Startup:** "Open Sluice when I sign in", off by default.
  - **Data:** how long history is kept, and where it lives.
- The top-bar theme toggle keeps working and stays in step with the Appearance card.

## Non-goals

- Editing retention. Any local user could shorten the machine-wide history, and the daemon has no settings path. Shown read-only: "Per-minute detail is kept 31 days and per-day totals 2 years." Left for after v1.
- Language, the tray, an update check (designed separately in `2026-12-19-update-check-design.md`), a Repair button on the version-mismatch banner.

## Anti-goals

- Silent elevation, or the GUI process running elevated.
- Uninstall deleting history by default, or without a confirmation that says so.
- A setting that appears to work and does not.

## Approaches

1. **A Settings view with cards (chosen).** One more view next to Live, Apps, Connections and Traffic, built from the same M3 cards. Simple, fits the existing drawer and state.
2. **A separate settings window.** More plumbing (a second webview) for four cards. Rejected.
3. **Put the actions in the banner and top bar.** Fine for first run, but Repair, Stop and Uninstall do not belong in a banner shown to people whose service is healthy. Rejected.

Retention: **read-only** (chosen) versus editable through a new daemon message restricted to administrators, versus editable by editing a file in the locked data folder. Both editable forms need a privileged settings path that does not exist yet, so they wait.

## Design

**Service card.** Shows the state from PR 2's `service_state`, in words: "Running", "Stopped", "Not installed", "Starting", "Stopping". Buttons by state: not installed offers Set up; stopped offers Start, Repair and Uninstall; running offers Stop, Repair and Uninstall; pending states offer none. Repair runs `sluiced setup` (it stops, replaces the exe, reinstalls and starts). Stop, Start and Uninstall run the matching `sluiced` word. The exe to run is the registered one, except Set up and Repair, which run `sluiced.exe` next to the app, as in PR 2. The command line is a fixed word, never built from input. Results use PR 2's `Elevated` outcomes: cancelled reads as cancelled, with no error styling.

**Uninstall.** A confirmation first: "Remove the Sluice service? Sluice will stop recording until you set it up again." with a checkbox, unticked, "Also delete my history", and the buttons Cancel and Remove. Ticked runs `sluiced uninstall --purge-data`, unticked `sluiced uninstall`. My call: the history stays unless the box is ticked, matching the `uninstall` default.

**Elevated launcher.** PR 2's `elevate.rs` grows from the two commands `setup_service` and `start_service` to one command that takes a fixed action name from a list (`setup`, `start`, `stop`, `uninstall`, `uninstall_purge`), maps it to the fixed arguments, and picks the exe as above. An unknown name is refused. My call.

**Appearance card.** Three choices, Follow Windows, Light, Dark, saved in local storage like today. Follow Windows clears the saved choice, so the theme tracks Windows again. Light and Dark save it. Pressing the top-bar toggle sets an explicit choice and the card shows it.

**Speed units.** A second row in the Appearance card: Bits per second (Kbps, Mbps) or Bytes per second (KB/s, MB/s), saved in local storage as `sluice.rateUnit`, bits by default. A signal holds it, so every screen that shows a speed changes at once. The chart keeps its series in bits and draws them divided by 8 in bytes mode, with the y axis picking its steps in the chosen unit.

**Startup card.** One switch. On writes the value `Sluice` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` as the quoted path of the GUI's own exe. Off deletes it. It reads as on only when that value points at this exe, so a moved portable folder shows off and turning it on repoints it. No elevation. The Run key and the value name are my call. Without a tray, the window opens at sign-in, and the card says so in a line.

**Data card.** The retention sentence, and the data folder path as text (`%ProgramData%\Sluice`). No Open button: the folder is locked to administrators. The 31 days and 2 years are written in the front end next to a comment naming the `sluice-store` constants they mirror, since the daemon does not report them. My call.

## Testing

- Unit (TypeScript): which Service buttons each state offers; the Uninstall choice maps to the right action; the theme preference helpers (Follow Windows clears the saved value, Light and Dark save it); no user-facing text contains a semicolon.
- Unit (Rust): the action name to arguments map, including that an unknown name is refused; the Startup read and write against a test key under `HKCU\Software\Sluice-Test-<pid>`, run for real unelevated, covering on, off, a value pointing at another exe, and removing a value that is not there.
- Live check, by hand, elevated: from Settings run Stop, Start, Repair, then Uninstall with the box unticked and confirm history is kept, then Set up again. Toggle the Startup switch and sign out and in. Decline UAC once on each kind of action.

## Left to the builder

- Card layout and wording beyond what is above, and where the Settings logic lives in the front end.
- The Run value when the exe path contains characters that need quoting.

## Open items

- Live check, not yet done.
- Windows 10 not checked.
