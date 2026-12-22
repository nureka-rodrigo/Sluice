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

IPtoASN's country ranges, public domain under PDDL, from the `@ip-location-db/iptoasn-country` package on jsDelivr. DB-IP Lite is finer but CC BY and gzip only, and MaxMind needs an account. Reading in the app's Rust side would need an HTTP client and a gzip or MMDB reader. In the webview, `fetch` and a binary search do it with no new dependency.

## Limits

A country is where the address is registered or routed, not always where the server stands. The package is rebuilt from time to time, and Update takes the latest.
