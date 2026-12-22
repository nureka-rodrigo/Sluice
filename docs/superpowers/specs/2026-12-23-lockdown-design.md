# Lockdown design (phase B, third part)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

One button that stops all network traffic at once, for when something looks wrong or the connection must be left free.

**Non-goals:** letting chosen apps through, a timer, a hotkey.

**Anti-goals:** a PC left offline with no visible cause. A lockdown that cannot be lifted.

## Behaviour

- Two Windows Firewall rules with no program, one in and one out, block everything. A block rule wins over any allow rule, so nothing can be excepted. That is why there is no list of apps to let through: it would need the firewall's default action changed, which touches other people's rules.
- Loopback is not filtered, and the app talks to the service over a named pipe, so Sluice keeps working.
- It asks before cutting off, with Cancel focused. While it is on, every screen has a banner with Restore, and the tray popup says so.
- It is stored with the history and restored when the service starts, so it lasts over a restart. The choice wins over rules removed by hand.
- It needs the same approval as any limit change. `sluiced limit lockdown on|off` is the elevated command.

## Never stuck offline

- The app reads the two rules from Windows itself, without admin, so the banner is right with the service stopped, broken or gone.
- `lockdown off` does not need the service: when it cannot be asked, the command removes the rules and clears the choice itself. Restore in the app runs it.
- A restore that cannot be saved still holds. The service overrules the stored choice and saves it when it can.
- Uninstalling lifts the lockdown first, before anything that can fail, and clears the choice, so a later install does not cut the network by surprise. It ends with an error if the rules are still there. An upgrade that runs the old uninstaller lifts it too.
- One rule of the two counts as cut off in part, and is repaired or cleared to match the choice.

## Parts

`Limiter` gains `set_lockdown` and `lockdown_state`. The store keeps a setting. The protocol gains `SetLockdown`, and `lockdown` and `lockdown_state` on the limits reply (version 12).
