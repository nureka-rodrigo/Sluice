# Quota design (phase B, second part)

Date: 2026-12-22. All choices here are proposals made while the user was away, and may be changed.

## Intent

An app is left alone until it has used a set amount of internet traffic, then blocked or capped, so one launcher or cloud drive cannot eat the month.

**Non-goals:** download caps, a quota over all apps together (the data plan warns for that), a quota period that follows the plan's reset day.

**Anti-goals:** a limit put on by mistake. A switch that looks on while nothing is blocked.

## Behaviour

- A limited app may carry a quota: an amount and "a day" or "a month", by the PC's calendar. The month is the calendar month, because the service does not know the plan's reset day.
- Used is download plus upload, to internet addresses and without an address, of every version of the program, from the daily totals of the history, so a day is the same day the Traffic screen shows.
- Until it is reached the limit waits, shown like a limit outside its hours, with what has been used. Reaching it applies the block or cap until the next day or month.
- With a schedule too, both must hold.
- History is written by the minute and all figures are read together once a minute, so an app can pass its quota by about two minutes of traffic.
- A figure that cannot be read counts as nothing: the limit stays off rather than going on by mistake.

## Parts

`sluice-core` holds the quota. The store keeps it beside the limit (schema 8) and adds up a program's traffic. The protocol gains `SetQuota`, and `quota` and `used` on each limit (version 11). `sluiced limit quota <path> off|<bytes> day|month` is the elevated command.
