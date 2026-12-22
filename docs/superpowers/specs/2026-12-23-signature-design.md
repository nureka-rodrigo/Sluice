# Unsigned program warning design (phase D)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

A program going online for the first time is more worth a look when nobody has signed it, or its file is not the one that was signed. Say so where the new-app alert is read.

**Non-goals:** judging a program safe or unsafe, naming the publisher, checking every running program, telling of a later change of publisher.

**Anti-goals:** any network request, so no online revocation check. A warning on Windows' own files.

## Behaviour

- On a new-app alert, in the list and the notification: "not signed by a publisher", "changed since it was signed", "signed by a publisher Windows does not trust" (distrusted or revoked), or "Windows could not confirm who signed it" (no certificate for the signer is held).
- A signed program, and one that cannot be checked, get no extra words.
- A file listed in a Windows catalog counts as signed. Packaged apps and games, files on other computers or behind links, and cloud files not yet downloaded are not checked. One file is read at a time.

## Parts

`signature.rs` in the app, as the signed-in user. No change to the service or the protocol.
