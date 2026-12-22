# Countries design (phase C)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

See where an app's connections go.

**Non-goals:** cities, a map, countries in history or the CLI.

**Anti-goals:** asking an online service about any address. Downloading anything unasked.

## Behaviour

- Settings has a Lists card. Countries is downloaded only when **Download** is clicked, updated only on **Update**, and can be removed.
- Connections shows the two-letter code beside each internet address, the full name in the tooltip, and the search finds the name.
- Lookups happen in the window. The list is kept in the webview's cache.

## Data and approaches

IPtoASN's country ranges, public domain under PDDL, from the daily release of `sapics/ip-location-db` on GitHub. DB-IP Lite is finer but CC BY, and MaxMind needs an account. The project's npm packages, which a web page could fetch, stopped in June 2026, and GitHub's release files allow no cross-origin `fetch`. So the app's Rust side downloads them with `ureq` and Windows' TLS, from addresses fixed there, and the webview parses and searches.

## Limits

A country is where the address is registered or routed, not always where the server stands. The files are rebuilt daily, and Update takes the latest. A proxy set only in Windows Settings is not used for the download.
