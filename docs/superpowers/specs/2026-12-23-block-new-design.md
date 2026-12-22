# Block new programs design (phase B, "ask to connect")

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

Hear about a program before it has had the network for long, and decide whether it keeps it.

**Non-goals:** holding a connection while the user answers. That needs a kernel driver, which is not planned (v1 design 6.1).

**Anti-goals:** a block nobody chose. A block that breaks Windows updates or Sluice itself.

## Behaviour

- Off by default. Changing it needs the same approval as a limit.
- When a program is new (the same test that raises the "new app" alert), the alert is stored with a mark to block it. The service then adds an ordinary block. A block that fails, or that a service stop cut short, is tried again.
- The mark tells the app which blocks were made this way: the alert says "was new, so Sluice blocked it" and has Unblock. A blocked program is told of even with new-app alerts off.
- Once the user blocks, unblocks, caps or removes a limit on a program, it is their choice. Nothing is blocked over it.
- A version of a known program is not new, as far as versions can be told from the path. An update installed in a differently named folder counts as new.
- Not blocked: what is under the Windows folder (but its user-writable parts are), Defender, Windows' own store apps, Edge and its web view, Click-to-Run, a feature update's folders, network shares, and whatever cannot be limited.
- Nothing is blocked in the quiet first day, when everything would be new. Settings says when it starts.
- When more than 10 programs are new at once, none is blocked: that is a lost history or a jumped clock, not 10 new programs.
- 50 of the 200 limit rows are kept for the user. At that point, blocks for programs whose file is gone are dropped, and if that is not enough the new program is not blocked.

## Limits

The block follows the first connection by up to a minute. The exempt folders are by path, not by signature, so this is a convenience and not a defence against malware that already has admin rights.

## Parts

Schema 9 (`new_blocks`), `block_new` and `block_new_from` on the limits reply, `for_new` on a limit, `SetBlockNew` (protocol 13), `sluiced limit new block|allow`, a switch in Settings.
