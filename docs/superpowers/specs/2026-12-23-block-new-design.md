# Block new programs design (phase B, "ask to connect")

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

Hear about a program before it has had the network for long, and decide whether it keeps it.

**Non-goals:** holding a connection while the user answers. That needs a kernel driver, which is not planned (v1 design 6.1).

**Anti-goals:** a block nobody chose. A block that breaks Windows updates or Sluice itself.

## Behaviour

- Off by default. Changing it needs the same approval as a limit.
- When the service stores a minute and a program is new (the same test that raises the "new app" alert), it adds an ordinary block for it. It shows and lifts like any other block, so "allow" is Unblock.
- A version of a known program is not new.
- Nothing under the Windows folder or Sluice's own folder is blocked, nor anything that cannot be limited.
- Nothing is blocked in the quiet first day, when everything would be new.
- The toast says the program was blocked.

## Limits

The block follows the first connection by up to a minute. A program whose only minute ends with the service stopping is told and not blocked.

## Parts

A store setting, `block_new` on the limits reply and `SetBlockNew` (protocol 13), `sluiced limit new block|allow`, a switch in Settings.
