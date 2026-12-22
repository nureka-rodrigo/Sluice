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
- A proxy alert does not say what the proxy is, since every user of the PC can read the alerts, and the value is one user's and may hold a password.
- A proxy is compared without its sign-in and query, and one on this PC without its port, so that tools which change these at every start are told once.
- Docker Desktop's own hosts lines are passed over.
- More than three new values at once are told as one alert with their number.
- At most five alerts a day about one setting of one user, so a value that keeps changing cannot push other alerts out.
- A removal is not told.
- In a hosts file of more than 5,000 lines, the lines that send a name nowhere are taken as one value, told as "The hosts file changed".
- Notifications are on by default, like the other alerts, with a switch in Settings.

## Limits

Not seen: a change made and undone within a minute, a proxy set for the whole system with `netsh winhttp` or by policy, a proxy written only to the connection settings blob, DNS over HTTPS and name resolution policy rules, and a hosts file moved through the registry.

## Parts

`sysconf.rs` in the service, schema 10 (`seen_settings`), three alert kinds (protocol 14).
