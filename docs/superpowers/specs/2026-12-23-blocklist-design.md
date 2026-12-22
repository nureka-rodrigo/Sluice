# Listed hosts design (phase D)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

Point out traffic to hosts known for ads or malware.

**Non-goals:** blocking, a list of the user's own, several lists, alerts and notifications.

**Anti-goals:** downloading anything unasked. Sending a host name anywhere to be checked.

## Behaviour

- Settings, Lists: **Download** fetches Steven Black's merged hosts list (MIT) from GitHub. **Update** and **Remove** as for countries.
- A connection whose host name is on the list is marked **Listed**. A host on the list in the Traffic screen says "On your list".
- A name matches exactly, as in a hosts file.

## Approaches

Blocking needs DNS or packet filtering, which would change how the PC resolves names or need a driver. Marking is what the data already allows. Matching in the webview needs no new code in the service.

## Limits

Only hosts whose name was seen in a DNS answer can match. A mark shows while the window is open, nothing is noted in the history.
