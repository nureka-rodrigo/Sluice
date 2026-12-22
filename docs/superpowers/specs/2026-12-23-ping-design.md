# Ping and dropout log design (phase C)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

After a lag or a disconnect in a game, a player wants to know whether it was their own Wi-Fi or something beyond it.

**Non-goals:** naming the faulty hop, speed tests, alerts for dropouts, choosing the addresses.

**Anti-goals:** any ping before the user turns it on. Blaming a router that never answers pings.

## Behaviour

- Off by default. The switch says what is pinged and how often.
- While on, and while the app runs (window or tray), the router and 1.1.1.1 are pinged every 5 seconds.
- Three internet pings lost in a row are a dropout, counted only on a network where 1.1.1.1 has answered. Elsewhere the card says that it has not.
- A dropout blames the router's side when the router was silent for most of it, or there was no way out. With a router that never answers, or none to ping, the side is left unsaid. What is known of a router is forgotten when another is joined.
- A gap of more than 30 seconds between rounds (sleep) ends a dropout. After a gap or a start, losses count once something has answered or half a minute has passed.
- Two hours of minutes and the last 200 dropouts are kept in `ping.json` in the app's own folder, written every five minutes and whenever a dropout changes.
- The card shows the last pings, the share lost in the last hour, a graph of that hour and the day's dropouts.

## Approaches

In the service (always running, any user, a new protocol and table) or in the app. The app was picked: it needs no admin rights to ping, runs in the tray anyway, and only the person who turned it on has their connection pinged.

## Limits

The dropout log is IPv4 only. Nothing is noted while Sluice is closed altogether.

## Per-app ping

A **Ping** button on each internet connection sends three pings to its address, over IPv4 or IPv6, and shows the average, under the app's name. Nothing is sent without the click. The rows hold their order while the pointer is over the App column or a ping button has keyboard focus. Passive round-trip times from Windows' TCP statistics were the other way: they cover TCP only, not the UDP that games use, and need the service to switch collection on for every connection.

