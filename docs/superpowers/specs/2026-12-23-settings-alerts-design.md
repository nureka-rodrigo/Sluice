# Network settings alerts design (phase D, first part)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

Malware that steals sign-ins often works by changing where traffic goes: the DNS server, the proxy or the hosts file. Say so when one of these gains something new.

**Non-goals:** judging whether a value is bad, undoing a change, router settings.

**Anti-goals:** an alert on every change of network. Any request to the network.

## Behaviour

- Once a minute the service reads the DNS servers set by hand (not those a network hands out), each signed-in user's proxy and setup script, and the hosts file.
- A value raises an alert the first time it ever appears. Gone and back again is quiet, so a VPN is told once.
- The first look only remembers. Each user's proxy has a first look of its own.
- More than three new values at once are told as one alert with their number.
- A removal is not told.
- A hosts file of more than 5,000 lines is taken as one value, so it is told when it changes at all.
- Notifications are on by default, like the other alerts, with a switch in Settings.

## Limits

Not seen: a change made and undone within a minute, a proxy set for the whole system with `netsh winhttp`, DNS over HTTPS settings, and a hosts file moved through the registry.

## Parts

`sysconf.rs` in the service, schema 10 (`seen_settings`), three alert kinds (protocol 14).
