# Limiting design (phase 4)

Date: 2026-12-22. Refines phase 4 in section 11 of `2026-12-16-sluice-v1-design.md`.

"User decision" marks what the user chose. Everything else is a proposal from the design and may be changed.

## 1. Intent

The user can block an app from the network, or cap how fast it uploads, so one app cannot use or hog the connection.

**Goals:** a per-app block switch, a per-app upload cap, a place to see and undo every limit.

**Non-goals:** download caps, schedules, presets per network, lockdown, quotas (phase B), limits by remote address, limit commands in the `sluice` CLI.

**Anti-goals:** a limit the user cannot find or undo. A switch that looks on but does nothing. A way for a program without admin rights to change limits while the prompt is on. Any added delay for apps without a limit.

## 2. Constraints

- No kernel driver.
- No use of remote addresses (connections design, open item (a)). Rules match the program path only.
- The service runs as LocalSystem, and its pipe accepts any signed-in user (`crates/sluice-ipc/src/transport.rs`, `PIPE_SDDL`). So the service itself must check who asks. A prompt shown only by the app protects nothing.
- Service budget stays under 30 MB and 1% CPU.
- UI text has no semicolons.

## 3. Behaviour

**Block**
- A switch per app. It cuts the program's own traffic, in and out, local network included.
- Work Windows does on a program's behalf, such as name lookups and background (BITS) downloads, goes through `svchost.exe` and is not stopped. UI text must not promise a total cut-off.

**Upload cap**
- A chip per app ("No cap" or "↑ 2 Mbps") opens a control with a slider, preset values and a number field, in the chosen speed unit. Lowest value 64 Kbps.

**Where the controls are** (v1 design, sections 8.0 and 8.1)
- Top apps rows and the Apps screen.
- A "Limited apps" card: "N upload-capped · N blocked". Clicking it opens Apps.
- Apps always lists limited apps, even with no traffic, so a blocked app can be unblocked.
- Controls are hidden until their PR ships, and disabled when the service is not reachable.

**Never limitable:** System, Unknown, `svchost.exe` and Sluice's own programs. The service refuses them, not only the UI.

**Who may change limits** *(user decision)*
- By default every change (set, raise, remove, block, unblock) shows the Windows admin prompt.
- Settings has "Ask for admin approval to change limits", on by default. Changing it in either direction needs admin. Off, any signed-in user's program can change limits, and the setting says so.

**Lasting**
- Limits stay after a restart of Windows and while the Sluice service is stopped. The Stop service text says so.
- Uninstalling removes every rule Sluice added to Windows. The list stays with the history, so reinstalling with history kept (and upgrades) brings the limits back. Deleting history deletes the list.

**App updates:** a program that moves to a new version folder (`app-1.2.3`) keeps its limit. The service adds the rule when it first sees the new path, so there is a short gap, and none is added while the service is stopped.

**When it cannot work:** if Windows Firewall is off or replaced by another product, or a rule fails to apply, the app says so and does not show the limit as active.

## 4. Approaches

| Way | Trade-off |
|---|---|
| **A. Windows Firewall for block, Windows QoS policy for caps** | No driver. Upload only. Caps unproven on a home PC |
| B. Block only | Smallest. No caps |
| C. WinDivert driver | Upload and download caps, but a driver, antivirus and anti-cheat risk, much more work |

Chosen: A, tested first, block shipped before caps *(user decision)*.

## 5. Throwaway test (before any product code)

On this machine (Windows 11 Pro, not domain-joined), targeting `curl.exe` only, a few MB of blank data to a public speed-test server:

| Question | If the answer is no |
|---|---|
| Does a QoS policy cap upload to within about 10% of 1 and 5 Mbps? | No PR 2. Ask the user about WinDivert |
| Does it match the full path, not only the file name? | Ask the user: cap by file name, or drop caps |
| Does a stored policy work, not only an `ActiveStore` one (which a restart clears)? | Service reapplies at start. Tell the user caps do not outlast a restart without it |
| Does it cap UDP (browsers use it) and IPv6? | Say what is not capped, ask the user |
| Does a cap apply to an upload already running? | The UI says it applies to new connections |
| Is the cap a total across several connections at once, not per connection? | Ask the user about PR 2 |
| Does a new firewall block cut an already open connection? | Say so in the UI text |

Test without the registry value `Services\Tcpip\QoS\Do not use NLA` first. Some guides say PCs outside a domain need it for QoS marking. Only if the cap fails, ask the user before setting it, because it affects the whole PC and needs a restart.

Everything the test creates is removed at the end.

## 6. Build notes

- `Limiter`, `LimitRule` (`crates/sluice-core`) and `Request::SetLimit` / `RemoveLimit` (`crates/sluice-ipc`) exist. The service answers "not supported yet" (`crates/sluice-daemon/src/server.rs`). `QosLimiter` (`crates/sluice-limit-win`) is a stub.
- `LimitRule.up_bps` is **bytes** per second, like `Rate`. Windows QoS takes bits.
- The service is the only writer of rules. It stores them in the history database (next schema version) and at start makes Windows match the list: add missing rules, remove leftover rules tagged as Sluice's.
- The service runs without history when the database cannot be opened (`crates/sluice-daemon/src/main.rs`). Then the list is unknown, not empty: leave Windows rules alone and disable the controls.
- With the prompt on, the app runs the installed `sluiced.exe` elevated with a new limit command, which sends the request over the pipe. The service checks that the caller is an elevated administrator. Follow `app/src-tauri/src/elevate.rs`. Its rule that no webview text reaches an elevated command line needs care here: validate and quote the path and number in Rust.
- New requests (list limits, change the setting) mean the next protocol version.
- `sluiced uninstall` removes the Windows rules. The installer hooks already call it, including during an interactive upgrade.
- Version-folder matching goes in `sluice-core`, so phase A alerts can reuse it.
- Store apps: check that a path rule blocks them. If not, hide the switch for them.

**PR 1, block:** storage, service check, protocol, setting, block switch, Limited apps card, uninstall cleanup.
**PR 2, caps:** QoS rules and the cap control.

## 7. Verification

- Unit tests: rule storage, refused apps, admin check decision, version-folder matching, bytes-to-bits, command-line quoting.
- By hand (elevated): block and unblock `curl.exe`, restart Windows, stop the service, upgrade, uninstall (no Sluice rules left in Firewall or QoS), prompt declined, prompt turned off, non-admin request refused.
- Caps: within about 10% in `iperf3` (needs installing) at several rates.
- Footprint measured with limits set.

## Left to the builder

Firewall and QoS API choice (COM, WMI or PowerShell), rule naming, message shapes, preset values, screen layout within the existing components.
