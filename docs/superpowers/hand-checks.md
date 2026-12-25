# Checks by hand

Everything that still needs a person, a real PC or administrator rights. CI covers what it can on an elevated runner. Tick an item and add the date and the result, or open an issue when it fails.

Releases from 0.4.0 to the end of the unattended run of 2026-12-22 were published without these checks.

## The new interface

Drawn and tried in Chrome with made-up data only (`pnpm --filter sluice-app dev`). These need the real window and the real service.

- [ ] The river is there the moment the window opens, and its numbers agree with Chart, Table and Task Manager.
- [ ] CPU of the open window at rest is no higher than with the live chart of 0.15.0. Closing the window frees it.
- [ ] After an hour with the river open, Task Manager shows no more memory for Sluice than after a minute. Minimised, its CPU falls to about zero, and the river is complete when the window comes back.
- [ ] Block, cap, times and an amount, each from a gate or from the page of an app. **Undo** takes them back, **Esc** ends a drag, and a decline at the admin prompt leaves everything as it was.
- [ ] After updating the app alone, the window offers **Update the service** and comes to life once that is done.
- [ ] The title bar wears the theme on Windows 11, light and dark, also when the theme changes while the window is open. Windows 10 keeps its normal bar.
- [ ] The small window next to the clock stays open through an admin prompt that one of its gates asked for, and closes on the next click elsewhere.
- [ ] **Look**, **Another font on this PC** lists the fonts of the PC, and the chosen one is still there after a restart of Sluice.
- [ ] The folded side with only icons is still folded after a restart of Sluice.
- [ ] On Now with a new alert, and on History, the picture glides with the wall when the side folds and unfolds, and never jumps up or down.
- [ ] A contrast theme and **Animation effects** off in Windows are followed, also when they change while Sluice is open.
- [ ] Moving the window between two screens with different scaling, such as 100% and 150%.
- [ ] Narrator reads the apps, their gates, what a drag would do and the messages.
- [ ] The new icon in the setup, the Start menu, the taskbar and next to the clock.

## Limiting

- [x] A block survives a restart of Windows (2026-12-22).
- [ ] Cap Chrome at 1 Mbps and at 5 Mbps and measure an upload. Other software already has QoS priority policies for it on the maintainer's PC.
- [ ] A cap survives a restart of Windows.
- [ ] With the QoS Packet Scheduler off on the adapter, Limits says caps do not work. Back on, they do.
- [ ] With Windows Firewall off, blocks show as not in effect. Back on, they work.
- [ ] Block a Store app. If it is not cut off, `c:\program files\windowsapps\` must become not limitable.
- [ ] A block and a cap with a VPN connected.
- [ ] Memory and CPU of `sluiced` and `WmiPrvSE` with 20 limited apps.
- [ ] Under `pnpm dev:live`, remove every cap before quitting when the installed version is older than 0.4.0: it does not know caps, so they stay in Windows.

## Installer, settings and release

- [ ] The interactive pages of the setup wizard.
- [ ] An interactive upgrade over an older version keeps history and "Open Sluice when I sign in".
- [ ] Uninstall with the history box unticked, then ticked.
- [ ] The portable ZIP on a PC without the service offers Set up.
- [ ] **The service** in Settings: Repair, Start, Stop and Uninstall.
- [ ] Windows 10 22H2.

## Capture and connections

- [ ] Receive events: compare the remote address and port Sluice lists with `netstat -ano` (connections design, open item (a)). Nothing may limit by remote address until this passes.
- [ ] DNS event 3008 layout: run `nslookup` while capturing and compare the names.
- [ ] No duplicate rows when the event's process differs from the connection table's.
- [ ] Minimising the window stops the connection stream.
- [ ] 2,000 connection rows stay smooth.
- [ ] On History, a part picked on the strip and one app, host or type alone look right with real traffic.

## Tray

- [x] With no window: 3.1 MB private memory, 0% CPU, no WebView2 processes (2026-12-22, release build with no service running). 5.4 MB after opening and closing the window.
- [x] With the installed service running and the icon updating: 3.1 MB private, 0.14% of one core, no child processes (2026-12-22).
- [ ] The tooltip and the graph icon in the colours of the theme, on a dark and a light taskbar, at 100% and 150% scaling.
- [ ] The popup: click to open, click again to close, click elsewhere to close, Escape, light and dark, a text size of 90% and 150% (it grows with it), a top or left taskbar, a second monitor.
- [ ] Close the window, open it again from the menu and from the Start menu. Connections still streams.
- [ ] Sign out and in: Sluice starts in the tray with no window.
- [ ] Shut Windows down with the tray running: no "app is preventing shutdown".
- [ ] Restart Explorer: the icon comes back.
- [ ] The portable ZIP keeps running in the tray.
- [ ] Upgrade and uninstall with the tray running, interactively: the setup asks to close Sluice, and Cancel leaves the service running.
- [ ] Double-click the tray icon with the window closed, minimised, behind another window and in front: the window comes to the front with the focus, and no popup stays or comes back, also after a slow double click. Open the popup right after a restart, before any Sluice window.
- [ ] Start Sluice twice in quick succession: one window.

## Data plan

- [x] With the installed service, a 0.1 GB allowance is read and the 100% warning is recorded (2026-12-22, test copy, so no toast). With the plan on the tray held 4.2 MB private and 0.09% of one core.
- [ ] An installed copy shows the toast, and a click on it opens the window.
- [ ] The portable ZIP: a toast may not show, as it has no Start menu entry.
- [ ] **Plan** on Now against your provider's figure, after a reset day and across it.
- [ ] Keyboard and screen reader use of the day and hour dropdowns (arrow keys move correctly in headless Edge).
- [ ] The dropdowns with a contrast theme of Windows.
- [ ] The plan line in the tray popup.

## Alerts

- [ ] A program that was never online before raises one alert and one toast within two minutes. An update of it into a new version folder raises none.
- [ ] A large upload from an app with some history (over 100 MB in ten minutes) raises one alert, once that day.
- [ ] A fresh install raises no new-app alerts on its first day, and an upgrade raises none for apps already in the history.
- [ ] **Block** on an alert blocks the app. **Dismiss**, **Clear the log**, **Do not warn about this app** and **Warn again** survive a restart of Sluice.
- [ ] The weekly summary arrives once on a Monday, with last week's figures.
- [ ] The service's memory and CPU with alerts on, over a day of normal use (under 30 MB and 1%).

## Schedules

- [ ] A block with times starts and ends within half a minute of them, also with Sluice closed.
- [ ] Times over midnight, on the days chosen and not the others.
- [ ] A restart of Windows inside and outside the hours leaves the right rules.
- [ ] Saving times asks for admin approval once, and a decline changes nothing.
- [ ] A change of the PC's time zone or clock is followed.

## Quotas

- [ ] A block with a 100 MB daily quota comes on within two minutes of the app passing it, also with Sluice closed, and lifts after midnight.
- [ ] The figure of what an app has used agrees with History for the same day.
- [ ] A monthly quota lifts on the 1st.
- [ ] A restart of Windows leaves a used-up quota's block in force.

## Export and command line history

- [ ] `sluice history` shows figures that match History for the same range, by app, host, type and time, and `--csv` and `--json` open cleanly.
- [ ] **Save as**, **Everything (JSON)** saves a `.json` file to Downloads.

## Cut everything off

Do these on a PC you can reach in person.

- [ ] Browsers, a call in progress and a ping fail, a connection already open stops, and Sluice still shows its screens.
- [ ] **Let traffic through** brings the network back without a restart.
- [ ] It stays cut off after a restart of Windows, and the window says so.
- [ ] `sluiced limit lockdown off` from an elevated prompt restores it with Sluice closed.
- [ ] Uninstalling while cut off brings the network back, and a reinstall does not cut it again.
- [ ] A decline at the admin prompt changes nothing.
- [ ] With the service stopped while cut off: the window still says so after opening it again, and **Let traffic through** brings the network back.
- [ ] WSL2 and a Hyper-V machine lose the network too. If they do not, the question has to say so.

## Click a spike

- [ ] On History, a click on a peak of the river or the chart picks that moment on every range, the list shows what moved then, and **Show the whole hour** (or day, week, month, year) returns.
- [ ] Clicks still land where pointed after the picture has moved on, the window was resized and the look changed.

## Block new programs

- [ ] With the setting on, a program never run before is blocked within a minute, a toast says so, and **Unblock** in the log lets it through and it stays let through.
- [ ] Defender updates, Windows Update, the Store and Edge keep working with the setting on for a few days.
- [ ] A program seen before, an update of one, and a Windows program are not blocked.
- [ ] With the setting off nothing is blocked.

## Network settings alerts

- [ ] Setting a DNS server by hand, turning on a proxy and adding a hosts line each raise one alert within a minute. Setting the same again raises none.
- [ ] Joining another network and connecting a VPN for the second time raise none.
- [ ] A first start raises none for what is already set.

## Unsigned program warning

- [ ] A new-app alert for an unsigned program says so, in the toast and in the log. One for a signed program (a browser, a Windows tool) says nothing more.

## Limit profiles

- [ ] Saving, switching and deleting each ask for admin approval once, and a decline changes nothing.
- [ ] Switching lifts limits the profile does not have and puts back those it has, times and daily amounts included.
- [ ] A profile set for a phone hotspot switches within a minute of joining it, also with Sluice closed, and not again after sleep or a restart.
- [ ] A VPN or virtual adapter does not keep switching profiles.
- [ ] Turning Wi-Fi off and on again within a minute does not switch again.
- [ ] `sluiced limit profile save "Phone hotspot"` from an elevated prompt works.

## Ping and dropout log

- [ ] Off after installing, and a network capture shows no pings from Sluice.
- [ ] On: the router and internet times agree with `ping` within a few ms, and they keep being noted with the window closed.
- [ ] Pulling the router's internet cable shows a dropout with "Your router answered". Turning Wi-Fi off shows one without.
- [ ] Sleep does not show as an hours-long dropout.

## Ping a connection

- [ ] **Ping** on an IPv4 and an IPv6 internet connection gives a time that agrees with `ping`.
- [ ] The result stays on its row while the list refreshes and after re-sorting.

## Services behind svchost

- [ ] Connections shows service names for `svchost` rows that match Task Manager's Services tab, and grouping splits them.

## New devices

- [ ] On a private network watched for more than 8 separate hours, a device that then talks on it is listed within a few minutes, once.
- [ ] Moving from a public network straight to a private one lists nothing from the public one.
- [ ] Nothing is listed on a network marked public.
- [ ] With the switch on, a notification shows. With it off (the default), only the log has it.
- [ ] A capture shows no traffic from the service for this.

## Countries

- [ ] Download in Settings works in the installed app, and Connections then shows codes that look right.
- [ ] The list is still there after closing the window and after a restart, and Remove takes it away.
- [ ] With the Connections screen open the app's memory stays reasonable, and closing the window frees it.

## Listed hosts

- [ ] Download in Settings works in the installed app, a visit to a listed host shows the mark in Connections and among the hosts of History, and Remove takes the marks away.

## Look-alike Wi-Fi

- [ ] With location access off, Settings says so and the button opens the right Windows page.
- [ ] With it on, joining a secured network and then an open one of the same name (a phone hotspot will do) shows a notification once.
- [ ] Note whether Windows shows the location-in-use icon at every check.
