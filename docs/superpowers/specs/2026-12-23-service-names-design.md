# Services behind svchost design (phase C)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

"svchost is using my connection" tells a user nothing. Say which Windows service it is.

## Behaviour

- In Connections, a `svchost` row is named by the services its process runs: one or two in full, then a count. All of them are in the tooltip and found by the search.
- Grouping by app makes one group for each `svchost` process, so that a group does not move or unfold when its name arrives.
- The app asks Windows every 10 seconds while the screen is shown, and at once, at most every second, for a process it does not know. It needs no admin rights, and the service and its protocol are unchanged.

## Not covered

The Live and Apps tables, history, alerts and limits still treat `svchost.exe` as one app, as its path is what identifies an app. Splitting those would need the service to record a service name with every byte, and a change to the stored history. A process that runs several services cannot be split: Windows does not say which one owns a connection through this call.
