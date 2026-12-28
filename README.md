<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo-light.svg" width="260" alt="Sluice">
  </picture>
</h1>

[![Latest release](https://img.shields.io/github/v/release/nureka-rodrigo/Sluice)](https://github.com/nureka-rodrigo/Sluice/releases/latest)
[![CI](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml/badge.svg)](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

**See which app is using your connection, and shut the gate on it.** Sluice is a light, local, open-source network monitor and limiter for Windows and Linux, built in Rust.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/now-dark.webp">
  <img src="docs/images/now-light.webp" alt="Sluice's first screen. The apps of this PC flow from left to right as streams, each as thick as its traffic, and end at gates in a wall. Beside the wall is the list of apps with their speeds.">
</picture>

Every app is a stream, as thick as its traffic. The streams run to a wall, and each app has a gate in it. Click a gate to block the app, or drag it down to cap its uploads.

[Download Sluice](https://github.com/nureka-rodrigo/Sluice/releases/latest) for Windows 10 or 11, Ubuntu, Debian or Fedora (64-bit), then follow [the install steps](#install). It is free and needs no account.

## What it does

What follows is for Windows. Linux has all of it, and [some things work in another way there](#on-linux).

### Shows what every app is doing

<p align="center">
  <img src="docs/images/chart.webp" width="32%" alt="The same traffic as a chart: download and upload over the last minute against an axis">
  <img src="docs/images/bars.webp" width="32%" alt="The same traffic as bars: one pair for each app, growing out of its gate">
  <img src="docs/images/table.webp" width="32%" alt="The same traffic as a table: the last minute, down, up and used today for each app">
</p>

- **Five pictures of the same traffic.** The river is one of them. Chart, Bars, Map and Table are one click away, and Sluice remembers the one you like. Point at any moment for its exact numbers.
- **A world map.** Lines run from your country to every country something is connected to, as thick as the traffic, with the number of open connections at the end. Countries are darker the more moved today, or in the time you look at in History. Click one to see its connections, or its past traffic alone. It needs the country list below. A country is where an address is registered or routed, which is not always where the server stands.
- **A page for every app.** Click an app for its speeds, what it used today and this month, who signed it, the hosts it talks to, its open connections, its alerts and its limit.
- **Connections.** Every open TCP connection and UDP flow, with its app, host, port, state and speed. Search, sort, group by app, and look at the internet or your local network alone.
- **Names for Windows services.** Windows runs many of them as `svchost`. Connections names each one by the services it runs, and keeps them apart.
- **Countries and listed hosts.** Download the country list, on the map or in Settings, and Sluice shows where each address is. Download a list of ad and malware hosts, and Connections and History mark what is on it. Nothing is blocked. Both are looked up on your PC.
- **Ping.** Every connection to the internet has a **Ping** button that shows how far away its server is. Turn on **Watch the connection** to see your own ping, the pings lost and each dropout of the last day, with whether your router still answered.

<p align="center">
  <img src="docs/images/map.webp" width="66%" alt="The same traffic as a world map: lines from the United Kingdom to other countries, each with its number of open connections, and countries shaded by how much moved today">
</p>

### Holds apps back

<p align="center">
  <img src="docs/images/gate.gif" width="630" alt="A gate is dragged down until its label says Cap uploads at 600 Kbps, and the stream behind it gets thin. A click on another gate blocks that app, and its stream dries up.">
</p>

- **Block.** One click on its gate cuts an app off from the network, and **Undo** brings it back. A block stops the program's own traffic. Windows still does name lookups and background downloads for it.
- **Cap uploads.** Drag the gate down to set how fast an app may upload, from 64 Kbps up. It uses a Windows traffic rule, so there is no driver, and downloads are not limited. The cap also covers what the app sends to your local network. Uploads Windows makes on an app's behalf in the background (BITS) are not capped.
- **Set times.** A block or a cap can apply only between two times on the days you choose, such as overnight. The service follows the PC's own clock. While the service is stopped, limits stay as they were.
- **Set an amount.** A block or a cap can wait until the app has used as much as you set, in a day or a month, then apply until the next one starts.
- **See every limit.** They are all in one place, with when each applies through the day. Keep them as a profile, such as Home or Phone hotspot, and switch by hand or when that network is joined.
- **Block new programs.** Off until you switch it on in Limits. A program that goes online for the first time is then blocked until you unblock it, there or in the log. The block lands within a minute of the first connection, not before it. What comes with Windows is let through, and so is everything Sluice saw during its first day.
- **Cut everything off.** One button cuts every program off from the network, and it stays cut off, after a restart too, until you let traffic through. To do that without the app, run `sluiced limit lockdown off` from an administrator terminal. It works even when the service is stopped. If you remove the two **Sluice lockdown** rules in Windows Firewall by hand instead, run that command too, or the service puts them back.

Windows asks for admin approval for each change, unless you switch off **Ask before limits change** in Limits.

<p align="center">
  <img src="docs/images/app.webp" width="49%" alt="The page of an app: its publisher, speeds and totals, and a large gate with a scale from no limit down to a block">
  <img src="docs/images/limits.webp" width="49%" alt="The Limits screen: four apps, each with a bar that shows when its limit applies through the day">
</p>

### Remembers

<p align="center">
  <img src="docs/images/history.webp" alt="The History screen: a month of traffic as a river, with the apps, how much each used, and the internet and the local network apart">
</p>

- **5 minutes to a year.** Usage by app, by remote host, by country and by type of traffic, in the same five pictures, with the internet and your local network apart. Drag over the strip at the bottom to zoom, click an app, host, country or type to see it alone, and save what you see as CSV or JSON.
- **What caused a spike.** Click a moment, and the list beside it shows the apps, hosts and types of traffic of just then.
- **Long memory.** The last day minute by minute, the last 31 days hour by hour and the last 2 years day by day, in a local database.
- **Data plan.** Set a monthly allowance, the day it resets and the hour. Sluice counts your internet use for the cycle, says when it will run out, and notifies you at 50%, 80% and 100%. Off until you switch it on.

### Tells you when something changes

<p align="center">
  <img src="docs/images/log.webp" alt="The log: alerts by day, such as an unusual upload, a new app online and a changed DNS server, with buttons to block an app">
</p>

- **New app online.** A notification the first time a program uses the internet, with **Block** beside it. It says when the program carries no publisher's signature, or has changed since it was signed. Windows checks that on the PC.
- **Unusual upload.** When an app sends far more than it usually does.
- **Network settings changed.** When a DNS server set by hand, a proxy or a hosts file line appears that this PC has not had before. Sluice reads them on the PC and asks nothing of the network.
- **New device on your network.** On a network you have marked as private in Windows, Sluice lists a device it has not seen there before, once it has watched the network for a few hours. It reads what Windows has already heard and sends nothing. The notification is off until you switch it on.
- **Look-alike Wi-Fi.** Turn it on in Settings to be told when you join a network by the name of one you know as secured, but without security. Windows needs location access for desktop apps for this.
- **Weekly summary.** Your internet use of last week and the apps behind it.

The log keeps every alert for 31 days. Each notification can be switched off, and an app can be silenced. Notifications may not show from the portable ZIP.

### Looks the way you like

<p align="center">
  <img src="docs/images/themes.webp" alt="One river in the eight themes Estuary, Polder, Dusk, Blueprint, Glacier, Peat, Lagoon and Ink, light above and dark below">
</p>

- **Eight themes, each light and dark.** Follow Windows or choose for yourself. You can also pick one colour for the water and one for the land. Sluice works out the rest and keeps the text easy to read.
- **Your font and size.** Sluice's own fonts, the one of Windows, one made for high legibility, a monospaced one or any other on your PC, from 90% to 150%, in roomy or compact rows.
- **More room for the picture.** Fold the side beyond the wall into a strip of icons. It opens while you use something on it, and folds again after.
- **As much motion as you want.** A flowing river, a calm one, or a picture that changes once a second. Speeds are in bits or bytes.
- **Everything from the keyboard.** Press **Ctrl+K** to find any app, screen or setting. Sluice follows the contrast themes and the animation setting of Windows.

### On Linux

- **Limits.** Blocks and upload caps work in the kernel (eBPF) and leave your firewall rules alone. A block cuts open connections too. Limits hold while the service is stopped. After a restart of the PC they need the service, which starts with it. Each change asks for your password.
- **Tray.** The icon shows where the desktop has room for one. Ubuntu does. GNOME on Debian and Fedora needs the AppIndicator extension, and without it closing the window quits Sluice. A click opens a menu, and **Quick look** in it opens the small window.
- **Names for services.** Programs written in Python, Node, Java and the like are named by the systemd service they belong to.
- **Who made a program.** There are no publishers' signatures. Sluice says which package, Snap or Flatpak a program is from, or that it is from none, or that its file has changed since it was installed.
- **New devices.** Linux does not know which networks are private. Switch on **This is my own network** in Settings while you are on one. A device that is only reached over IPv6 is not noticed.
- **Profiles and Wi-Fi.** Following the network, and the look-alike warning, need NetworkManager.
- **Not limited:** Sluice itself, systemd, and the programs for the network, sign-in and passwords.

### Stays small and private

<img src="docs/images/popup.webp" align="right" width="300" alt="The small window next to the clock: a short river, the five busiest apps with their gates, and a button that cuts everything off">

- **Light.** Closing the window frees it completely. A small icon stays next to the clock and draws the last minute. Click it for the busiest apps and their gates, or double-click it to open the window. You can turn it off, and you can have Sluice open when you sign in.
- **Private.** There is no account, no cloud and no telemetry, and your history never leaves your machine. Sluice goes online only for what you ask of it:
  - It checks for updates if you click **Check for updates** or switch on **Check when Sluice opens**. That request asks GitHub for the list of releases, so GitHub sees your IP address, as with any web request.
  - With **Watch the connection** on, it pings your router and 1.1.1.1, a Cloudflare server, every 5 seconds. The **Ping** button on a connection sends three pings to that address.
  - Lists you download in Settings come from GitHub.
- **A command line.** `sluice top` prints the same live per-app rates in a terminal, and `sluice top --json` prints one JSON line per update for scripts. `sluice history` prints what was used by app, host, traffic type or time, as a table, CSV or JSON, for example `sluice history --range 7d --by hosts --csv`.
- **Open source.** GPLv3. Read every line and build it yourself.

## Install

On Linux, go to [Linux](#linux).

**You need** Windows 10 or 11 (64-bit) and the permission to approve one administrator prompt.

### Option 1: the installer (recommended)

1. Open the [latest release](https://github.com/nureka-rodrigo/Sluice/releases/latest) and download `Sluice_<version>_x64-setup.exe`.
2. Run it. Windows may say **"Windows protected your PC"**, because the download is not code signed. Choose **More info**, then **Run anyway**. (Check the download first if you like, see [Verify your download](#verify-your-download).)
3. Approve the administrator prompt. This happens **once**, because Sluice installs a small background service that can see which app is using the network. The Sluice window itself never runs as administrator.
4. Finish the wizard. Sluice installs to `C:\Program Files\Sluice`, adds a **Sluice** entry to the Start menu and starts the service. If WebView2 is missing, the installer downloads it, so you need an internet connection only in that case.
5. Open **Sluice** from the Start menu. The river starts to flow within a few seconds.

### Option 2: the portable ZIP

1. Download `Sluice_<version>_x64-portable.zip` from the latest release and unpack it anywhere.
2. On Windows 10, install the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) first. Windows 11 includes it.
3. Run `sluice-app.exe`. The window offers to **Set up** the background service. Click it and approve the one administrator prompt. If you decline, nothing is installed and the offer stays, so you can try again later.

Use the installer **or** the portable ZIP, not both. Both put the service in `C:\Program Files\Sluice`.

### Check that it works

In Sluice, open **Settings**. **The service**, on the right, should say **Running**. If it is stopped or not installed, every screen says so and has a **Start** or **Set up** button. **Repair** in Settings puts the service back in order.

### Update

Run the newer `Sluice_<version>_x64-setup.exe` over the old one. It upgrades in place and keeps your history. Installing an older version over a newer one is refused, because an older Sluice may not understand newer history.

### Uninstall

Open **Settings**, then **Apps**, then **Installed apps**, find **Sluice** and choose **Uninstall**. Uninstalling lifts every block and upload cap. By default your history and settings are kept, and a reinstall brings them back. Tick **Also delete my history and settings** to remove them too. History lives in `C:\ProgramData\Sluice`, which only administrators can open.

If you used the portable ZIP, open Sluice's **Settings** and choose **Uninstall** under **The service**, then delete the unpacked folder and `C:\Program Files\Sluice`.

### Linux

**You need** a 64-bit Intel or AMD PC with systemd: Ubuntu 22.04, Debian 12, a current Fedora, or newer. The kernel has to be 5.15 or later, with BTF and cgroup v2, which these have. If something is missing, the service says so in `journalctl -u sluiced` and stops.

1. Download the package from the [latest release](https://github.com/nureka-rodrigo/Sluice/releases/latest): `Sluice_<version>_amd64.deb` for Ubuntu and Debian, `Sluice-<version>-1.x86_64.rpm` for Fedora.
2. Install it from the folder it is in:

   ```sh
   sudo apt install ./Sluice_<version>_amd64.deb       # Ubuntu, Debian
   sudo dnf install ./Sluice-<version>-1.x86_64.rpm    # Fedora
   ```

3. Open **Sluice** from your apps. The service runs already, and starts with the PC.

**Update** by installing the newer package in the same way. **Remove** Sluice with `sudo apt remove sluice` or `sudo dnf remove sluice`, which lifts every limit and keeps your history in `/var/lib/sluice`. `sudo apt purge sluice` deletes the history too. On Fedora, delete that folder.

The package for Fedora is checked in a container by CI, and has not been tried by hand on a Fedora PC.

### Verify your download

The downloads are **not code signed**, so check them. Each release has a `SHA256SUMS.txt` and build attestations.

```powershell
Get-FileHash .\Sluice_<version>_x64-setup.exe -Algorithm SHA256
# the hash must match the line for that file in SHA256SUMS.txt from the same release

gh attestation verify .\Sluice_<version>_x64-setup.exe --repo nureka-rodrigo/Sluice
# proves the file was built by this repository's release workflow (needs the GitHub CLI)
```

Do the same for the ZIP if you use it. On Linux, `sha256sum` prints the hash of a package, and `gh attestation verify` works in the same way.

## Build from source

Requirements: Windows 10/11, [rustup](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools with the "Desktop development with C++" workload, Node.js 22+ and pnpm 10.

```powershell
git clone https://github.com/nureka-rodrigo/Sluice
cd Sluice
pnpm install                   # front-end packages and git hooks
cargo build                    # daemon, CLI, libraries
cargo test
pnpm dev:live                  # service + GUI in one step, one admin prompt
pnpm app:dev                   # GUI only, for a service that already runs
pnpm --filter sluice-app dev   # the GUI in a browser with made-up data, at http://localhost:1420
```

To build the same installer and portable ZIP the releases use, run `scripts\package-release.ps1`. It writes them to `target\release\dist`. For Linux, see [CONTRIBUTING.md](CONTRIBUTING.md#getting-set-up-linux).

<details>
<summary>Repository layout</summary>

```
crates/sluice-core          types, Capture/Limiter traits, rate engine
crates/sluice-store         SQLite history and rollups
crates/sluice-ipc           daemon <-> client protocol
crates/sluice-capture-win   ETW + Win32 connection tables
crates/sluice-limit-win     blocking with Windows Firewall, upload caps with Windows QoS
crates/sluice-capture-linux eBPF + /proc
crates/sluice-limit-linux   blocking and upload caps with eBPF
crates/sluice-daemon        sluiced, the privileged service
crates/sluice-cli           sluice, scriptable CLI with JSON output
app/                        Tauri 2 + SolidJS desktop app
packaging/linux/            the systemd service and the install scripts of the packages
docs/                       maintainer notes and design docs
```

</details>

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report security issues privately as described in [SECURITY.md](SECURITY.md).

## Support Sluice

Sluice is free and open source, with no ads, telemetry or account. If it helps you, you can support its development:

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/nureka.rodrigo)

## Licence

Copyright (C) 2026 Nureka Rodrigo. Licensed under the [GNU GPL v3](LICENSE).
