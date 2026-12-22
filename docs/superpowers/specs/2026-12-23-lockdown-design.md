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
- It is stored with the history and restored when the service starts, so it lasts over a restart.
- It needs the same approval as any limit change. `sluiced limit lockdown on|off` is the elevated command.
- Uninstalling removes the rules and clears the choice, so a later install does not cut the network by surprise.
- If the rules are not in effect, or are in effect against the choice, the banner says which.

## Parts

`Limiter` gains `set_lockdown` and `locked_down`. The store keeps a setting. The protocol gains `SetLockdown`, and `lockdown` and `lockdown_active` on the limits reply (version 12).
