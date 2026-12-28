# World map

Date: 2026-12-27. Approved by the user on 2026-12-27. What the user decided is marked as such, the rest are proposals they approved with it.

## Intent

See at a glance where in the world this PC is talking to, now and in the past.

Sluice can name the country of an open connection, as text on Connections, once the country list is downloaded (`2026-12-23-countries-design.md`). Past traffic has no country, as history stores the names of hosts without their addresses. The user moved the map from "after v1" into v1 and named GlassWire's as the reference: a view of the traffic screen, where countries with traffic in the chosen period are shaded, and live lines run from the user's country to the others with the number of open connections.

**Non-goals:** cities, limiting by country (limits match programs only), countries in the CLI and in exports, a home country other than the one set in Windows.

**Anti-goals:** asking an online service about any address, the user's own included. Downloading anything unasked. A map that is pretty but says something untrue, or that makes the window or the service heavier.

## Approaches

| Question | Choice | Not chosen |
|---|---|---|
| Place | **A fifth picture on Now and History**, beside River, Chart, Bars and Table *(user decision)* | On Now only, which falls short of the reference. A List and Map switch on Connections, live only |
| Look | **Shading and lines** *(user decision)* | Circles sized by traffic, easier to compare but further from the reference. Shading alone, which says nothing about now |
| Drawing | Inline SVG, in a chunk of its own that is loaded when Map is first picked | Canvas or WebGL, which cost graphics memory and need their own hit testing. A map library, which is a new runtime dependency |
| Outlines | Natural Earth 1:50m, public domain, cut down by a script to one bundled file of at most 200 KB | 1:110m, which has no Singapore or Malta. Map tiles, which go online |
| Projection | Equal Earth, a short formula | Mercator, which blows up the north and misleads where area is shaded |
| Country of past traffic | The service keeps an address per host, and the app looks its country up | A lookup in the service, which would load the 11 MB list into a LocalSystem process |

## What people see

**Now**

- Lines run from the user's country to each country with an open connection, as thick as the speed now, download and upload side by side in their colours. The number at the end is how many connections are open. They change once a second and do not move otherwise.
- Shading is what moved today, in four steps, each ten times the one before. The legend says so, with amounts.
- Pointing at an app on the bank, or opening its page, leaves only its lines. The gates stay in use.
- A click on a country with open connections opens Connections, narrowed to it.

**History**

- Shading only, for the time on show. Lines would mix now with then.
- A click on a country leaves only its traffic, as a filter with a chip, like a click on a host.
- Countries and hosts both say where to, so picking one of each shows the traffic of both.
- The bank has a fourth list, Countries, as soon as the country list is there. It is also the table with the same values that every picture must have.

**Both**

- Land and sea are the land and the water of the theme. The shades are mixed from land and ink, so that blue and orange keep their one meaning.
- A small country has a dot, so that it is not missed. Numbers that would overlap are one number with their sum, and part again when zoomed in.
- Zoom with the wheel, the buttons, or `+`, `-` and `0`. Move by dragging or with the arrow keys. Every number is a button that says "Ireland, 12 connections, 4.1 Mbps down, 0.3 Mbps up".
- Pointing at a country shows its name and exact figures.
- What has no country is said beside the legend. Local traffic is not on the map.
- Without the country list there is a plain map, one sentence and a Download button.
- The lines begin at the country set in Windows. It is never looked up online. Where Windows has none, there are numbers without lines.
- The popup next to the clock draws Bars when Map is picked, as it does for Table.

## Service

- A table `host_ips` holds the last address of each named internet host. A host that is known by its address only needs none. Schema version 12.
- `TrafficHost` gains `ip` and `scope`. Protocol 18.
- A traffic query takes up to 500 hosts in its filter, as many as a reply lists, since a country can have hundreds. Apps and types stay at 32. A request may be 64 KB at most, so with very long names the app sends the busiest hosts that fit.
- Exports and `sluice history --json` keep the fields they have. Neither carries an address.

## Limits

- A country is where an address is registered or routed, not always where the server stands.
- History keeps one address per host. A host that moves between countries counts for the last one, in all of its history.
- Traffic from before the update shows as not known where, unless its host was stored as a bare address.
- Borders are those of Natural Earth, which draws who controls a place. Some countries have laws about maps, which matters for a listing in the Microsoft Store. The map writes no names on it, and the notices say that Sluice takes no position.

## Left to the builder

Sizes, timings, the wording of the legend, where exactly the numbers merge, and how the four lists fit on a narrow bank.
