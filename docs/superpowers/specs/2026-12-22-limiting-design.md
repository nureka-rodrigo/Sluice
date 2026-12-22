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
- The Top apps header counts them: "N blocked", with upload caps added when they ship. No stat card of its own, so the top row stays at four *(user decision, 2026-12-22)*.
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
| **A. Windows Firewall for block, Windows QoS policy for caps** | No driver. Upload only. Proven by the test in section 5 |
| B. Block only | Smallest. No caps |
| C. WinDivert driver | Upload and download caps, but a driver, antivirus and anti-cheat risk, much more work |

Chosen: A, tested first, block shipped before caps *(user decision)*.

## 5. Throwaway test (run 2026-12-22, before any product code)

On Windows 11 Pro, not domain-joined, over Wi-Fi, with renamed copies of `curl.exe` and a small UDP sender. `Services\Tcpip\QoS\Do not use NLA` was not set, and no `gpupdate` was needed.

| Question | Result |
|---|---|
| Does a QoS policy cap upload close to the target? | Yes. 0.98 Mbps at 1, 4.95 Mbps at 5 (uncapped: 16 to 39 Mbps) |
| Does it match the full path? | Yes. A copy with the same name in another folder stayed uncapped. Matching by file name alone also works |
| Does a stored policy work, not only an `ActiveStore` one? | Yes, both |
| Does it cap UDP and IPv6? | Yes: TCP over IPv4 and IPv6, UDP over IPv4 and IPv6 |
| Does a cap apply to an upload already running? | Yes, within a second, TCP and UDP |
| Is the cap a total across connections? | Yes. 4.9 Mbps for three connections from one process, 4.8 from three processes |
| Does a firewall block cut an open connection? | Yes, TCP and UDP. New connections are refused, the other copy is unaffected, and removing the rules restores it |

Not tested: a stored policy after a Windows restart, a path written in lower case (app ids are lower case), a real browser over QUIC, Store apps, a third-party firewall.

**Second test** (2026-12-22, before PR 2), same PC, with a renamed `curl.exe`:

| Question | Result |
|---|---|
| Can a cap be made through WMI (`MSFT_NetQosPolicySettingData`, store `localhost`) without the NetQos commands? | Yes. 0.98 Mbps at 1, and `Get-NetQosPolicy` lists it |
| Does a cap still win over another program's policy for the same app? | Not answered. A policy written straight to `HKLM\SOFTWARE\Policies\Microsoft\Windows\QoS` was not applied, so there was nothing to beat. Microsoft documents one policy per flow, with a full path more specific than a file name |

This PC has 109 such registry policies from other software, matching by file name and setting a priority mark only.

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

**PR 1, block:** storage, service check, protocol, setting, block switch, blocked count, uninstall cleanup.
**PR 2, caps:** QoS rules and the cap control.

## 7. Verification

- Unit tests: rule storage, refused apps, admin check decision, version-folder matching, bytes-to-bits, command-line quoting.
- By hand (elevated): block and unblock `curl.exe`, restart Windows, stop the service, upgrade, uninstall (no Sluice rules left in Firewall or QoS), prompt declined, prompt turned off, non-admin request refused.
- Caps: within about 10% in `iperf3` (needs installing) at several rates, also after a restart and with the lower-case app id as the path.
- Footprint measured with limits set.

## 8. Checked by hand

- 2026-12-22, PR 1: a block survives a restart of Windows.
- PR 2 (upload caps): not yet checked by hand.

## Left to the builder

Firewall and QoS API choice (COM, WMI or PowerShell), rule naming, message shapes, preset values, screen layout within the existing components.
