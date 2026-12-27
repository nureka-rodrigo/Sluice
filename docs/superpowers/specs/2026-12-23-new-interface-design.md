# New interface

Date: 2026-12-23. Approved by the user on 2026-12-23.

This replaces the Material Design 3 dashboard of the v1 design (§8). It decides how Sluice looks, how it is laid out and what people can change about it. What the app measures and limits stays as it is.

## 1. Why

v0.15.0 has almost every planned feature. What holds back v1.0.0 is the look: a stock dashboard of equal cards that could belong to any product. The user asked for a redesign from scratch, with care for type, motion and themes, real control over the interface, and freedom to leave the usual dashboard layout. Two wishes came later: font family and text size as settings, and a choice of how usage is shown, because not everyone will like a river.

**It works when** the app can be recognised from one screenshot, nothing it could do before is lost, and people can make it look the way they want.

**Not part of this:** cutting v1.0.0, download caps, new monitoring features, Linux.

**It has failed if** the picture is pretty but slow to read, if the service or the window gets heavier, or if a control on screen shows something that is not true.

## 2. Decisions by the user (2026-12-23)

| Question | Answer |
|---|---|
| Main picture | River, with Chart, Bars, Map and Table one click away. The choice is remembered |
| First open | Lands on the river, with the switch in view |
| Default theme | Estuary: pale blue water, buff land, magenta gates |
| Logo and app icon | An S whose upper end is a gate, picked by the user from three marks |

## 3. Approaches

| Approach | Trade-off | Verdict |
|---|---|---|
| **The wall:** a picture of the traffic on the left, apps on the right, one gate per app between them | Own identity, taken from the name. Limits sit where the traffic is. The picture needs its own drawing code | **Chosen** |
| A better dashboard: same cards, new colours and type | Least work, lowest risk. Still looks like every other monitor | Not chosen |
| A map of hosts around the PC | Striking. Hard to read values from, and needs the country list, which is a download | Not chosen |

For the technology: Tauri 2 and SolidJS stay, as nothing here is held back by them. uPlot goes, because four pictures need one engine, one scale and one set of colours. No new runtime dependency.

## 4. The wall

Every screen has the same three parts.

- **Water**, on the left: the picture, or the screen's main content.
- **Wall**, a dark band 6 px wide. On Now and History it has one gate per app.
- **Bank**, on the right: the list of apps, or the screen's controls. It takes 28% of the window, between 370 and 460 px at 100% text. It folds into a strip of icons, on the user's wish, and that holds for every screen and is remembered. Only Hosts and Types on History have no strip, as they have no icons to show. The strip unfolds only as long as it is needed: while Find or one of its controls is in use, and when "Cut everything off" did not reach the firewall and needs a choice.

Screens: **Now**, **History**, **Connections**, **Limits**, **Log**, **Settings**. The bar at the top holds the name, the screens and the Look button on the water, and Find on the bank.

### 4.1 Now

![Now: the river, the wall with its gates and the apps on the bank](../../images/now-light.webp)

- **Headline:** one plain sentence about the traffic right now, then the download and upload rates. The sentence speaks of a share of the current traffic. Sluice does not know the speed of the line and never claims to. It holds for at least 5 s, so it does not flicker.
- **Picture**, with its switch at the top right, next to the wall.
- **Bank:** the newest unread alert with its actions, "7 apps on the network", the apps, and "Cut everything off" at the bottom.
- **Facts** along the bottom: used today, plan (this month without one), ping, connections, peak today. Each opens the screen it belongs to. A fact without data is not shown, and those that do not fit are left out.

### 4.2 The five pictures

They share the data, the gates and the position of the rows.

- **River.** Each app is a stream as thick as its traffic, over the last 75 s. Upload lies on top of download. The streams run side by side and fan out to their gates. Names are written on the thicker streams and float along with the moment they belong to. A scale bar gives the measure. Pointing at a moment, or moving to it with the arrow keys, shows the exact values.
- **Chart.** Download and upload as two lines on one axis, with a crosshair. Pointing at an app shows that app's lines and dims the total.
- **Bars.** One bar per app growing out of its gate, with a mark where its cap is.
- **Map.** Lines to the countries that something is connected to, and countries shaded by what moved today. It came later, with `2026-12-27-world-map-design.md`. In the popup, Bars take its place.
- **Table.** The last minute, down, up and used today for every app, lined up with the bank. This is the full list, and the picture a screen reader should use.

| Chart | Bars | Table |
|---|---|---|
| ![Chart](../../images/chart.webp) | ![Bars](../../images/bars.webp) | ![Table](../../images/table.webp) |

One setting holds the choice, for Now and History alike.

### 4.3 Rules for the river

- The river lies high in its bed, so that water runs level or down to its gates and never climbs.
- The internet is on the left and this PC on the right. Lines on the water run that way with the download and the other way with the upload. They fade out where the water is thin.
- What nobody measured is not drawn. The water fades in where the first measurement is.
- Thickness is linear. Only in the last stretch before the wall does a stream narrow to fit its gate. An app that is alive but thinner than 1.2 px is drawn 1.2 px thick.
- Water has no corners. It runs in curves from second to second, so a burst of a single second is a quarter lower and a little longer, with as much in it. A stream that begins or ends swells or dries up within a second. For this the live picture trails the newest measurement by 1.75 s. The chart goes through every value, and pointing gives the exact ones in both.
- The scale eases and never drops below about 1 Mbps, so background chatter stays a trickle.
- The order follows the traffic over the visible time, not the instant. Neighbours swap only when the lower one leads by a quarter, at most one swap every 10 s, and never while the bank is pointed at or has the focus. New apps join at the bottom.
- As many apps as fit, 8 at most, then "and 5 more", which opens the Table.
- An app gets its shade of blue when it joins and keeps it. If a swap puts two equal shades side by side, the one that moved takes a free one.
- A blocked app keeps its place, with a dotted dry bed.
- 30 frames a second at rest, full rate during a drag or a change, none while the window is hidden or another screen is open.
- The graphics card draws the water (WebGL 2). Filling the same shapes on a plain canvas took more processor time than 0.15.0's whole window. The plain canvas stays as the way out for a PC where the card cannot be used, and both look the same.

### 4.4 The gate

It replaces the Block switch, the cap chip and the cap dialog.

![One gate is dragged down to a cap, another is shut with a click](../../images/gate.gif)

| What is true | What the gate shows |
|---|---|
| No limit | Plate up, in ink |
| Upload cap in effect | Plate lowered in the gate colour. The lower, the slower |
| Blocked, in effect | Plate all the way down |
| Asked for, not confirmed yet | Plate stays where it is. An outline shows where it is going |
| Limit waiting for its hours or its amount | Outline only, at its place |
| Limit set but not in effect | Outline with a break in it, and the reason on the row |
| Cannot be limited (Sluice itself, shared Windows services) | An opening without a plate |

- Click, Space or Enter: block or unblock. It is a switch for assistive technology, named "Block Chrome".
- Drag down: cap uploads. The label beside it says what letting go will do, "Cap uploads at 4 Mbps", then "Block" at the bottom. Esc cancels.
- Drag up from blocked: a cap, or no limit at the top.
- Every change is followed by a message with Undo, which brings back all of the limit, its times and its amount too.
- Caps hold back uploads only, so upload lies on top of each stream, where the plate meets it first.
- Dragging is a shortcut. Exact values, times and amounts are on the app's page.

### 4.5 App page

![The page of an app, with its gate seen from the front](../../images/app.webp)

Clicking an app turns the bank into the page of that app and dims the other streams. It shows the rates now, what was used today and this month, the publisher's signature, its limit, the hosts it talks to, its open connections and its alerts. Back, or Esc, returns to the list. It opens from every screen that names an app. The gates in the wall stay in use beside it. On History the hosts are those of the time on show, and the page can leave only this app in the picture. Everywhere else it leads to the app's history.

The limit is a large gate seen from the front, with uploads flowing above downloads, so it shows what a cap holds back. Its plate is the slider for the cap and can be moved with the arrow keys. Beside it is the cap as a number, and under it the times and the amount. Nothing takes effect before Save, which changes all of it at once and asks Windows once. An app that is never limited has a sentence that says why.

### 4.6 History

![History: a month as a river](../../images/history.webp)

The same picture for 5 minutes, an hour, a day, a week, a month or a year. The headline says how much and when ("2.5 GB in the last hour"), and beside the totals stands what it mostly was.

- **Amounts, not speeds.** A stream is as thick as what moved in one step of time, from a minute to a week, so the picture and the lists beside it speak of the same bytes. The scale says so ("50 MB per minute"). Only the last 5 minutes are drawn as speeds, second by second, like Now.
- **The bank** lists Apps, Hosts or Types. A row has its amount and a bar of what came in and went out. A click on an app opens its page. A click on a host or a type leaves only its traffic in the picture, and the river then runs straight to the wall, as there are no gates for these. Below the rows stands internet against local traffic, which filter as well.
- **Filters** stand above the picture, each with a way to drop it. Find narrows the picture like a filter.
- **The strip** under the picture shows the whole range. A stroke over it, its two handles or a click picks a part, and so does a click on the picture, which picks the moment with one step on each side. The strip works with the arrow keys too.
- **"Save as"** exports what is on show as CSV (usage over time, apps, hosts, types) or all of it as JSON.
- The numbers along the bottom of Now open History at what they are about: today, this month, the half hour around the peak.
- A long range is read again less often, from every 2 seconds up to an hour to once a minute from a week on, as adding it up costs the service the most.

### 4.7 The other screens

These are a list on the water and what goes with it on the bank, each with its own scroller.

| Connections | Limits | Log |
|---|---|---|
| ![Connections](../../images/connections.webp) | ![Limits](../../images/limits.webp) | ![Log](../../images/log.webp) |

- **Connections:** the table on the water. Where the connections lead, the protocol, grouping by app and the quality of the line on the bank. Speeds are the average of three seconds, so that the order matches the numbers and does not jump, and the order holds while the pointer moves over the rows. A click on an app opens its page, on a host its history. Only the rows down to what is in view are built, as there can be two thousand. With less room the protocol and state move under the port, then the app under its host, then port and age go.
- **The line** is drawn as this PC, the router and the internet on one line, which is broken where the answers end. Under it is the last hour, with the minutes in which pings were lost in ink.
- **Limits:** every limit is a row that ends at its gate in the wall. Beside the name a band shows where that gate stands from midnight to midnight, hanging from the top like the plate: a cap is less deep than a block, hours behind us are pale, a limit that waits for an amount is an outline. Under it are the words, "Off until 17:00" or "On all the time", and a gauge for the amount. "Limit another app" lists the apps without a limit, in the same rows with the same gates. A row stays while its gate is in use, also when its limit is taken off. Blocking of new programs, limit profiles, the admin approval switch and "Cut everything off" are on the bank.
- **Log:** alerts on a line through each day, with a filled mark for those that are new since the last visit. The kinds, silenced programs and "Clear the log", which asks first, are on the bank.
- **Settings:** one page on the water, with the name of each part in the margin: Look, Window, Notifications, Data plan, Wi-Fi safety, Lists, Your history, Updates. The service with its state and what can be done with it is on the bank, and "Support Sluice" under it. Settings that belong to another screen stay there (block new programs, profiles and admin approval on Limits, the line on Connections). A question in ink comes before uninstalling. The colour of the gates is only for limits, so no other button wears it.
- **Find** (Ctrl+K): narrows the current screen as you type. Under the field it offers what else the words can lead to: apps of the last month, screens and settings, at most seven, best match first. The arrow keys and Enter open one, and the setting it leads to is marked for a moment. Apps that are on the bank anyway are not offered twice, but Enter opens them.

### 4.8 States

- **No service yet, or stopped:** the river bed is dry. One sentence says why, one button sets it up or starts it. Nothing else competes with it. On the very first open the bank has no apps to list, so it shows what the wall is for: an open, a lowered and a shut gate with their water, and how to move one. Once traffic flows, a note above the apps says it again until "Got it" or the first gate that is moved.
- **Another version of the service:** said in the same place, with "Update the service" where the service is the older one.
- **An update of Sluice:** a strip on the water under the bar. The log has the note about the service there too, as the log is kept without it.
- **A message** after a change stays for some seconds, longer while it is pointed at or has the keyboard. The keyboard always goes back to where it was, and never to nowhere.
- **Everything cut off:** all gates are shut, the headline says so, and the button turns into "Let traffic through". Cutting off keeps its confirmation, because remote desktop is cut as well. Windows knows of it without the service, so the way back is there while the service is stopped too.
- **Nothing on the network:** "The network is quiet".

### 4.9 The popup next to the clock

<img src="../../images/popup.webp" width="330" alt="The popup: a short river with five gates">

Now in small, 440 x 500, for a look and a quick block: the totals over forty seconds of the river, about five apps with working gates, what the plan or the day came to, "Cut everything off" and "Open Sluice". It draws the picture that is chosen in the window. Where that is the table, for which it is too small, it draws the bars. A click on an app goes on in the window, at that app's page. It grows with the text size, but never beyond the desktop. An app's name comes before the words about its limit, which get one line. It closes when it loses the keyboard, except to a prompt of Windows that it caused itself, and on Esc.

## 5. Look

- **Two surfaces**, water and land. No cards, no shadows. Controls have 4 px corners.
- **Colour has one meaning each.** Blue is download, orange is upload (or the theme's pair), and the gate colour is only for limits. Text is always ink, with a small colour key beside it.
- **Italic for what flows**, as on maps: rates, amounts, times and the names on the water. Names in lists and controls are upright.
- **Type:** Ysabeau Office for the headline and figures, Geologica for everything else, both with figures of equal width. Atkinson Hyperlegible Next for the "High legibility" choice. All bundled, all under the SIL Open Font License.
- **Motion:** time flowing is the only movement nobody asked for. Everything else answers an action. Numbers in a list stand in columns as wide as the widest, so nothing beside them moves when they change.
- **Scrollbars:** a slim thumb in the soft ink of its ground, without a track. The bar is wider than the thumb, so it is as easy to catch as any other.
- **Icons:** the existing outline set, 24 px grid, 2 px round strokes. Apps show their own icon.
- **Words:** sentence case, plain verbs, everyday programs in examples. User-facing text has no semicolons.

### 5.1 Themes

![One river in all eight themes, light above dark](../../images/themes.webp)

Eight, each in light and dark: Estuary, Polder, Dusk, Blueprint, Glacier, Peat, Lagoon and Ink. Ink has the highest contrast and is used when a Windows contrast theme is on.

A theme gives ten colours per mode: water, land, ink, a softer ink and a line for each surface, down, up and gate. Everything else is worked out from them. `app/src/look/themes.ts` is the only file in the front end that names a colour. CSS and canvas both read from it.

Rules every theme must pass, checked by a test:

- Ink on water and land at least 7:1, softer ink at least 4.5:1.
- Down, up and gate at least 3:1 on water and on land, and all three shades of down at least 3:1 on water.
- Down, up and gate told apart by people with red-green colour blindness (OKLab distance at least 8) and by everyone else (at least 15).
- Text on a stream and on a gate-coloured button at least 4.5:1.

### 5.2 What people can change

| Control | Choices |
|---|---|
| Theme | The eight, or your own. Light, dark, or match Windows |
| Make your own | Pick a water and a land colour. Sluice works out the rest and keeps text readable |
| Picture | River, Chart, Bars, Map, Table |
| Font | Sluice, Windows, High legibility, Monospace, or any font on this PC, from a list that shows each in itself |
| Text size | 90 to 150% |
| Spacing | Roomy or compact |
| Motion | Match Windows, full, calm (no flow lines), still (one step a second) |
| Speed units | Bits or bytes per second |
| Bank | Open, or folded to icons. The button is on the bank itself |

The Look button opens these over the current screen, so changes show on your own traffic at once. Settings has the same panel.

Kept in the browser store under `sluice.look`, as the window needs it before the first paint. An older `sluice.theme` is taken over. Speed units stay in the app's preferences, where they are today. A damaged or unknown value falls back to its default, one by one.

## 6. Service and app shell

- **Protocol 17.** `RecentReply.rates` holds the time of each of the last 360 ticks and, for each app, its up and down rate at each. It is only sent when a client asks for it, as it is large and a window needs it once. The service keeps it in memory for at most 64 apps and folds the rest into one row. It is not saved. Without it the river would be empty when the window opens.
- **Protocol 18** adds the last address and the place of each host to a traffic reply, for the map. See `2026-12-27-world-map-design.md`.
- `TrafficReply.streams` holds up and down per bucket for the 8 busiest apps of the query and one row for the rest, lined up with `buckets`. Under every filter the streams add up to the buckets.
- **Minutes for the last day.** The store answers from its minutes for a window that starts up to half an hour before the last 24 hours, as a window of "24 hours" does when it begins on a whole bucket. It fell back to hours before, which put a day into 24 steps.
- **Limits in one change.** `SetLimit`, and `sluiced limit set` on the command line, replace the block, the cap, the times and the amount of an app together, so one admin prompt is enough and a block for the night does not start by blocking at once.
- **Who signed a program** is answered for any program on a drive of this PC, not only for those with an alert.
- **Title bar:** the Windows title bar stays and takes the colour of the water on Windows 11. On Windows 10 it is light or dark. Under a contrast theme it is left to Windows. An own title bar would lose the snap layouts menu.
- **Tray:** the graph next to the clock uses the theme's down and up colours, those for a light or for a dark taskbar as Windows has it, whatever the window shows. They and the text size, which the popup needs before it opens, are kept in the app's preferences.
- **Fonts on this PC** are listed by the app shell, as a page cannot ask for them. Symbol fonts and the old raster fonts are left out.

## 7. Limits to hold

- WCAG 2.1 AA. Everything works by keyboard: in every list the arrow keys go to the same button of the row above or below, and where a list can be long, the filters on the bank come before it. What has the keyboard is never under a heading that stays at the top. Readable at 150% scaling, and whole in every window from 800 x 520 up, at every text size and in the widest font. Reduced motion and Windows contrast themes are respected: under a contrast theme the text and the grounds take the user's colours, and download, upload, the wall and the gates take those of Ink.
- Window from 800 x 520 up.
- No remote fonts, scripts or images.
- At rest the window uses no more processor time than 0.15.0's live chart. The service stays under 30 MB and 1%.
- Tables change at most once a second.

## 8. Left to the builder

- The colours of Glacier, Peat, Lagoon and Ink, within §5.1.
- Exact spacing, sizes and timings.
- How the headline is worded in each case, within §4.1.
