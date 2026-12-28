# Checks by hand

Everything that still needs a person, a real PC or administrator rights. CI covers what it can on an elevated runner. Tick an item and add the date and the result, or open an issue when it fails.

The maintainer reported every check dated 2026-12-27 or 2026-12-28 as done on that day, without separate results.

Releases from 0.4.0 to the end of the unattended run of 2026-12-22 were published without these checks.

## The new interface

Drawn and tried in Chrome with made-up data only (`pnpm --filter sluice-app dev`). These need the real window and the real service.

- [x] The river is there the moment the window opens, and its numbers agree with Chart, Table and Task Manager (2026-12-27).
- [x] CPU of the open window at rest is no higher than with the live chart of 0.15.0. Closing the window frees it (2026-12-27).
- [x] After an hour with the river open, Task Manager shows no more memory for Sluice than after a minute. Minimised, its CPU falls to about zero, and the river is complete when the window comes back (2026-12-27).
- [x] Block, cap, times and an amount, each from a gate or from the page of an app. **Undo** takes them back, **Esc** ends a drag, and a decline at the admin prompt leaves everything as it was (2026-12-27).
- [x] After updating the app alone, the window offers **Update the service** and comes to life once that is done (2026-12-27).
- [x] The title bar wears the theme on Windows 11, light and dark, also when the theme changes while the window is open. Windows 10 keeps its normal bar (2026-12-27).
- [x] The small window next to the clock stays open through an admin prompt that one of its gates asked for, and closes on the next click elsewhere (2026-12-27).
- [x] **Look**, **Another font on this PC** lists the fonts of the PC, and the chosen one is still there after a restart of Sluice (2026-12-27).
- [x] The folded side with only icons is still folded after a restart of Sluice (2026-12-27).
- [x] On Now with a new alert, and on History, the picture glides with the wall when the side folds and unfolds, and never jumps up or down (2026-12-27).
- [x] A contrast theme and **Animation effects** off in Windows are followed, also when they change while Sluice is open (2026-12-27).
- [x] Moving the window between two screens with different scaling, such as 100% and 150% (2026-12-27).
- [x] Narrator reads the apps, their gates, what a drag would do and the messages (2026-12-27).
- [x] The new icon in the setup, the Start menu, the taskbar and next to the clock (2026-12-27).

## Limiting

- [x] A block survives a restart of Windows (2026-12-22).
- [x] Cap Chrome at 1 Mbps and at 5 Mbps and measure an upload. Other software already has QoS priority policies for it on the maintainer's PC (2026-12-27).
- [x] A cap survives a restart of Windows (2026-12-27).
- [x] With the QoS Packet Scheduler off on the adapter, Limits says caps do not work. Back on, they do (2026-12-27).
- [x] With Windows Firewall off, blocks show as not in effect. Back on, they work (2026-12-27).
- [x] Block a Store app. If it is not cut off, `c:\program files\windowsapps\` must become not limitable (2026-12-27).
- [x] A block and a cap with a VPN connected (2026-12-27).
- [x] Memory and CPU of `sluiced` and `WmiPrvSE` with 20 limited apps (2026-12-27).
- [x] Under `pnpm dev:live`, remove every cap before quitting when the installed version is older than 0.4.0: it does not know caps, so they stay in Windows (2026-12-27).

## Installer, settings and release

- [x] The interactive pages of the setup wizard (2026-12-27).
- [x] An interactive upgrade over an older version keeps history and "Open Sluice when I sign in" (2026-12-27).
- [x] Uninstall with the history box unticked, then ticked (2026-12-27).
- [x] The portable ZIP on a PC without the service offers Set up (2026-12-27).
- [x] **The service** in Settings: Repair, Start, Stop and Uninstall (2026-12-27).
- [x] Windows 10 22H2 (2026-12-27).

## Capture and connections

- [x] Receive events: compare the remote address and port Sluice lists with `netstat -ano` (connections design, open item (a)). Nothing may limit by remote address until this passes (2026-12-27).
- [x] DNS event 3008 layout: run `nslookup` while capturing and compare the names (2026-12-27).
- [x] No duplicate rows when the event's process differs from the connection table's (2026-12-27).
- [x] Minimising the window stops the connection stream (2026-12-27).
- [x] 2,000 connection rows stay smooth (2026-12-27).
- [x] On History, a part picked on the strip and one app, host or type alone look right with real traffic (2026-12-27).

## Tray

- [x] With no window: 3.1 MB private memory, 0% CPU, no WebView2 processes (2026-12-22, release build with no service running). 5.4 MB after opening and closing the window.
- [x] With the installed service running and the icon updating: 3.1 MB private, 0.14% of one core, no child processes (2026-12-22).
- [x] The tooltip and the graph icon in the colours of the theme, on a dark and a light taskbar, at 100% and 150% scaling (2026-12-27).
- [x] The popup: click to open, click again to close, click elsewhere to close, Escape, light and dark, a text size of 90% and 150% (it grows with it), a top or left taskbar, a second monitor (2026-12-27).
- [x] Close the window, open it again from the menu and from the Start menu. Connections still streams (2026-12-27).
- [x] Sign out and in: Sluice starts in the tray with no window (2026-12-27).
- [x] Shut Windows down with the tray running: no "app is preventing shutdown" (2026-12-27).
- [x] Restart Explorer: the icon comes back (2026-12-27).
- [x] The portable ZIP keeps running in the tray (2026-12-27).
- [x] Upgrade and uninstall with the tray running, interactively: the setup asks to close Sluice, and Cancel leaves the service running (2026-12-27).
- [x] Double-click the tray icon with the window closed, minimised, behind another window and in front: the window comes to the front with the focus, and no popup stays or comes back, also after a slow double click. Open the popup right after a restart, before any Sluice window (2026-12-27).
- [x] Start Sluice twice in quick succession: one window (2026-12-27).

## Data plan

- [x] With the installed service, a 0.1 GB allowance is read and the 100% warning is recorded (2026-12-22, test copy, so no toast). With the plan on the tray held 4.2 MB private and 0.09% of one core.
- [x] An installed copy shows the toast, and a click on it opens the window (2026-12-27).
- [x] The portable ZIP: a toast may not show, as it has no Start menu entry (2026-12-27).
- [x] **Plan** on Now against your provider's figure, after a reset day and across it (2026-12-27).
- [x] Keyboard and screen reader use of the day and hour dropdowns (arrow keys move correctly in headless Edge) (2026-12-27).
- [x] The dropdowns with a contrast theme of Windows (2026-12-27).
- [x] The plan line in the tray popup (2026-12-27).

## Alerts

- [x] A program that was never online before raises one alert and one toast within two minutes. An update of it into a new version folder raises none (2026-12-27).
- [x] A large upload from an app with some history (over 100 MB in ten minutes) raises one alert, once that day (2026-12-27).
- [x] A fresh install raises no new-app alerts on its first day, and an upgrade raises none for apps already in the history (2026-12-27).
- [x] **Block** on an alert blocks the app. **Dismiss**, **Clear the log**, **Do not warn about this app** and **Warn again** survive a restart of Sluice (2026-12-27).
- [x] The weekly summary arrives once on a Monday, with last week's figures (2026-12-27).
- [x] The service's memory and CPU with alerts on, over a day of normal use (under 30 MB and 1%) (2026-12-27).

## Schedules

- [x] A block with times starts and ends within half a minute of them, also with Sluice closed (2026-12-27).
- [x] Times over midnight, on the days chosen and not the others (2026-12-27).
- [x] A restart of Windows inside and outside the hours leaves the right rules (2026-12-27).
- [x] Saving times asks for admin approval once, and a decline changes nothing (2026-12-27).
- [x] A change of the PC's time zone or clock is followed (2026-12-27).

## Quotas

- [x] A block with a 100 MB daily quota comes on within two minutes of the app passing it, also with Sluice closed, and lifts after midnight (2026-12-27).
- [x] The figure of what an app has used agrees with History for the same day (2026-12-27).
- [x] A monthly quota lifts on the 1st (2026-12-27).
- [x] A restart of Windows leaves a used-up quota's block in force (2026-12-27).

## Export and command line history

- [x] `sluice history` shows figures that match History for the same range, by app, host, type and time, and `--csv` and `--json` open cleanly (2026-12-27).
- [x] **Save as**, **Everything (JSON)** saves a `.json` file to Downloads (2026-12-27).

## Cut everything off

Do these on a PC you can reach in person.

- [x] Browsers, a call in progress and a ping fail, a connection already open stops, and Sluice still shows its screens (2026-12-27).
- [x] **Let traffic through** brings the network back without a restart (2026-12-27).
- [x] It stays cut off after a restart of Windows, and the window says so (2026-12-27).
- [x] `sluiced limit lockdown off` from an elevated prompt restores it with Sluice closed (2026-12-27).
- [x] Uninstalling while cut off brings the network back, and a reinstall does not cut it again (2026-12-27).
- [x] A decline at the admin prompt changes nothing (2026-12-27).
- [x] With the service stopped while cut off: the window still says so after opening it again, and **Let traffic through** brings the network back (2026-12-27).
- [x] WSL2 and a Hyper-V machine lose the network too. If they do not, the question has to say so (2026-12-27).

## Click a spike

- [x] On History, a click on a peak of the river or the chart picks that moment on every range, the list shows what moved then, and **Show the whole hour** (or day, week, month, year) returns (2026-12-27).
- [x] Clicks still land where pointed after the picture has moved on, the window was resized and the look changed (2026-12-27).

## Block new programs

- [x] With the setting on, a program never run before is blocked within a minute, a toast says so, and **Unblock** in the log lets it through and it stays let through (2026-12-27).
- [x] Defender updates, Windows Update, the Store and Edge keep working with the setting on for a few days (2026-12-27).
- [x] A program seen before, an update of one, and a Windows program are not blocked (2026-12-27).
- [x] With the setting off nothing is blocked (2026-12-27).

## Network settings alerts

- [x] Setting a DNS server by hand, turning on a proxy and adding a hosts line each raise one alert within a minute. Setting the same again raises none (2026-12-27).
- [x] Joining another network and connecting a VPN for the second time raise none (2026-12-27).
- [x] A first start raises none for what is already set (2026-12-27).

## Unsigned program warning

- [x] A new-app alert for an unsigned program says so, in the toast and in the log. One for a signed program (a browser, a Windows tool) says nothing more (2026-12-27).

## Limit profiles

- [x] Saving, switching and deleting each ask for admin approval once, and a decline changes nothing (2026-12-27).
- [x] Switching lifts limits the profile does not have and puts back those it has, times and daily amounts included (2026-12-27).
- [x] A profile set for a phone hotspot switches within a minute of joining it, also with Sluice closed, and not again after sleep or a restart (2026-12-27).
- [x] A VPN or virtual adapter does not keep switching profiles (2026-12-27).
- [x] Turning Wi-Fi off and on again within a minute does not switch again (2026-12-27).
- [x] `sluiced limit profile save "Phone hotspot"` from an elevated prompt works (2026-12-27).

## Ping and dropout log

- [x] Off after installing, and a network capture shows no pings from Sluice (2026-12-27).
- [x] On: the router and internet times agree with `ping` within a few ms, and they keep being noted with the window closed (2026-12-27).
- [x] Pulling the router's internet cable shows a dropout with "Your router answered". Turning Wi-Fi off shows one without (2026-12-27).
- [x] Sleep does not show as an hours-long dropout (2026-12-27).

## Ping a connection

- [x] **Ping** on an IPv4 and an IPv6 internet connection gives a time that agrees with `ping` (2026-12-27).
- [x] The result stays on its row while the list refreshes and after re-sorting (2026-12-27).

## Services behind svchost

- [x] Connections shows service names for `svchost` rows that match Task Manager's Services tab, and grouping splits them (2026-12-27).

## New devices

- [x] On a private network watched for more than 8 separate hours, a device that then talks on it is listed within a few minutes, once (2026-12-27).
- [x] Moving from a public network straight to a private one lists nothing from the public one (2026-12-27).
- [x] Nothing is listed on a network marked public (2026-12-27).
- [x] With the switch on, a notification shows. With it off (the default), only the log has it (2026-12-27).
- [x] A capture shows no traffic from the service for this (2026-12-27).

## Countries

- [x] Download in Settings works in the installed app, and Connections then shows codes that look right (2026-12-27).
- [x] The list is still there after closing the window and after a restart, and Remove takes it away (2026-12-27).
- [x] With the Connections screen open the app's memory stays reasonable, and closing the window frees it (2026-12-27).

## World map

- [x] Updating from 1.1.0 keeps all history, and the window offers **Update the service** until the service has been updated too (2026-12-28).
- [x] **Map** on Now without the country list offers **Download**, and draws lines and numbers once that is done. Nothing is downloaded before the click (2026-12-28).
- [x] The lines begin in the country set in Windows under **Region**. With a region that is no country there are numbers without lines (2026-12-28).
- [x] Speeds and numbers on the map agree with Connections, and a click on a country opens it with only that country (2026-12-28).
- [x] After a day of traffic, History shades the countries, the Countries list adds up to the internet total, and a click on a country leaves only its traffic (2026-12-28).
- [x] With Map open for an hour, Sluice uses no more processor time or graphics memory than with River (2026-12-28).
- [x] Narrator reads the numbers on the map, and `+`, `-`, `0` and the arrow keys work (2026-12-28).
- [x] After a day with the new service, `sluiced` is still under 30 MB of memory and 1% of the processor (2026-12-28).

## Listed hosts

- [x] Download in Settings works in the installed app, a visit to a listed host shows the mark in Connections and among the hosts of History, and Remove takes the marks away (2026-12-27).

## Look-alike Wi-Fi

- [x] With location access off, Settings says so and the button opens the right Windows page (2026-12-27).
- [x] With it on, joining a secured network and then an open one of the same name (a phone hotspot will do) shows a notification once (2026-12-27).
- [x] Note whether Windows shows the location-in-use icon at every check (2026-12-27).

## Linux

On a real Ubuntu or Debian PC with GNOME, at the PC itself and not over SSH. If everything stays cut off, `sudo sluiced limit lockdown off` restores the network.

- [ ] The `.deb` installs, the service runs, and Sluice opens from the apps. A browser download and a video call are counted under the right apps.
- [ ] River, Chart, Bars, Map and Table draw smoothly. Fonts, icons, and light or dark follow the desktop.
- [ ] The tray icon shows live speeds, its menu opens **Quick look**, and closing the window keeps Sluice there. On GNOME without the AppIndicator extension, closing quits and Settings says why.
- [ ] A notification shows, and a click on it opens the window. Sluice opens at sign-in when that is on.
- [ ] The password prompt comes up for Stop, Start and a limit. Declining it leaves everything as it was.
- [ ] Block a browser with a download running: it stops at once, and other apps go on. Undo brings it back.
- [ ] Cap an upload that runs already, then lift the cap.
- [ ] Cut everything off, restart the PC, and restore the network.
- [ ] A profile follows the network when it is joined.
- [ ] **Watch the connection** finds the router, and **Ping** answers.
- [ ] Look-alike Wi-Fi knows the network that is joined.
- [ ] A proxy set in GNOME, a DNS server set by hand and a line in `/etc/hosts` each raise an alert.
- [ ] With **This is my own network** on, a new device raises an alert once Sluice has watched for a few hours.
- [ ] The page of an app names its package. A program copied to the home folder is said to be from none.
- [ ] Install a newer package with the window open, then remove Sluice: limits are lifted and the history stays. Purging deletes it.
- [ ] `sluiced` stays under 30 MB and 1% CPU with about 50 apps.
