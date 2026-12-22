# Schedules design (phase B, first part)

Date: 2026-12-22. All choices here are proposals made while the user was away, and may be changed.

## Intent

A block or an upload cap can apply only at certain times, such as no game launcher uploads in the evening.

**Non-goals:** more than one time span per app, dates or holidays, named presets (the next part), per-network profiles.

**Anti-goals:** a switch that looks on while nothing is blocked. A schedule the user cannot find.

## Behaviour

- One span per limited app, over its block and cap together: two times of day and the days it starts on. An end before the start is on the next day.
- Without a span the limit always applies, as before. Lifting both the block and the cap forgets the span.
- A new version folder of the app keeps the span.
- Changing it needs the same approval as any limit change.
- Outside the span the firewall rules and QoS policy are removed, and the app shows the limit as waiting: a dimmed switch, a dashed cap chip and the times.
- The service follows the PC's local time and looks every ten seconds. While it is stopped, the rules stay as it left them, as limits do.

## Parts

`sluice-core` holds the span and what it covers. The store keeps it beside the limit (schema 7). The protocol gains `SetSchedule` and `schedule` and `waiting` on each limit (version 10). `sluiced limit schedule <path> off|<from> <to> <days>` is the elevated command.
