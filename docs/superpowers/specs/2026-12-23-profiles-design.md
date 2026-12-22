# Limit profiles design (phase B)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

The limits wanted on a phone hotspot (hold back updates and backups) are not those wanted at home. Keep sets of limits and switch between them without editing each program.

**Non-goals:** profiles by time of day (schedules do that), editing a profile in place, a different set per user.

**Anti-goals:** limits changing by surprise. Losing what the user changed by hand on a network. Unblocking a program that was blocked for being new.

## Behaviour

- A profile is a copy of all limits of the moment: blocks, caps, times and amounts. Saving under the same name replaces it. At most 20.
- Switching makes the limits equal the profile: the others are lifted. Blocks made automatically for new programs are left as they are, and are not saved in a profile.
- A profile can be set for the network the PC is on. A network has one profile.
- The service switches when such a network is joined. It does not switch again after a drop of under a minute, sleep, or a restart on the same network, so changes made there by hand stay. Setting a profile for a network does not switch to it there and then.
- When the network in use has been gone for a minute and another with a profile is up, that one's profile comes on.
- The button names the network it will set.
- On a network without a profile nothing changes.
- Every change needs the same approval as a limit. Switching by network needs none, since setting it up did.

## Parts

`limits/profiles.rs` in the service, `network.rs` in `sluice-limit-win` (Network List Manager), schema 11, protocol 15, `sluiced limit profile save|apply|delete|here|away <name>`, a card on the Settings screen.

## Approaches

A copy of the whole list, or per-profile changes on top of a base list. The copy was picked: what a profile does can be seen from it alone.
