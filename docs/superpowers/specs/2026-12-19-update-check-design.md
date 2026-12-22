# Update check

## Intent

Users have no way to learn that a newer Sluice exists short of watching GitHub. Tell them, without breaking the rule that Sluice makes no network calls unless they ask.

## Goals

- A "Check for updates" button on the Settings screen.
- A "Check when Sluice opens" switch, **off by default**.
- When a newer version exists, say which one and open its GitHub release page.

## Non-goals

- Downloading or installing inside the app (the Tauri updater and `latest.json`).
- Checking on a timer. The window closes completely, so "when Sluice opens" is once per launch.
- Telling the user anything when an automatic check fails.

## Design

- The page reads `https://api.github.com/repos/nureka-rodrigo/Sluice/releases` with `fetch`. It takes the highest `vX.Y.Z` tag among releases that are not drafts, **pre-releases included**: every release so far is marked pre-release, so `/releases/latest` answers 404.
- The content security policy allows that one host in `connect-src`, next to Tauri's IPC.
- The page never passes a link to open. It passes a version, and `open_release_page` builds the GitHub URL from three checked numbers.
- The request sends no cookies and no referrer. GitHub sees the IP address and the web view's user agent, as with any web request.

## Approaches

- **`fetch` from the page (picked).** No new dependency, uses the Windows proxy settings, and the logic is plain TypeScript that Node can test. It opens the content security policy to one host.
- **An HTTP crate in the Tauri process.** Keeps the policy closed, at the price of a dependency tree for a single request.
- **The Tauri updater.** Installs in place, but needs a signing key, a release pipeline change and upgrade testing with the service. Still the plan if in-app updates are wanted later (v1 design, "Updates").
