# Unsigned program warning design (phase D)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

A program going online for the first time is more worth a look when nobody has signed it, or its file is not the one that was signed. Say so where the new-app alert is read.

**Non-goals:** judging a program safe or unsafe, naming the publisher, checking every running program, telling of a later change of publisher.

**Anti-goals:** any network request, so no online revocation check. A warning on Windows' own files.

## Behaviour

- On a new-app alert, in the list and the notification: "not signed by a publisher", "changed since it was signed" or "signed by a publisher Windows does not trust".
- A signed program, and one that cannot be checked, get no extra words.
- A file listed in a Windows catalog counts as signed. Packaged apps and files on network shares are not checked.

## Parts

`signature.rs` in the app, as the signed-in user. No change to the service or the protocol.
