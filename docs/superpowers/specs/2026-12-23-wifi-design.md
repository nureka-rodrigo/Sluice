# Look-alike Wi-Fi design (phase D)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

An "evil twin" is an open network given the name of one you trust. Tell the user when they have joined one.

**Non-goals:** disconnecting, checking certificates, twins of networks that were open to begin with.

**Anti-goals:** false alarms from mesh nodes and mixed WPA2 and WPA3. Asking for location access unasked.

## Behaviour

- Off by default, in Settings. While on, and while the app runs, the joined Wi-Fi is read every 30 seconds.
- The names of networks joined with a password or certificate are remembered (the last 500), in `wifi.json` in the app's own folder.
- Joining one of those names with no security shows a notification and a row in the card, once for each time it is joined. **This is expected** keeps that name quiet from then on. Turning the watch off forgets all the names.
- Windows 11 gives the joined network only to apps with location access. Without it the card says so and links to the Windows page. Sluice does not change that setting.

## Approaches

Comparing the access point's address (BSSID) or the exact WPA version alarms on mesh networks and roaming. A twin that wants a password of its own cannot pass the handshake with a PC that knows the real one, so the case left is no security at all, and that is what is warned of. The watch is in the app, not the service, because Windows ties the permission to the user.
