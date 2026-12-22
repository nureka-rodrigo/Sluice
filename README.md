# Sluice

[![Latest release](https://img.shields.io/github/v/release/nureka-rodrigo/Sluice)](https://github.com/nureka-rodrigo/Sluice/releases/latest)
[![CI](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml/badge.svg)](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)

**See which app is using your connection.** A light, local, open-source per-app network monitor for Windows, built in Rust.

<p align="center">
  <img src="docs/images/sluice-live.png" alt="Sluice's Live screen: download and upload rates, a network activity graph and the top apps">
</p>

## Features

- **Live, per app.** See the download and upload rate of every app right now, with a rolling activity graph and today's peaks. The graph can also show the last hour, day or week.
- **Apps.** A table of every app using the network, with its download, upload and total, and a short trend line for the last minute.
- **Block.** Cut an app off from the network with one switch, and see every block in one place. Windows asks for admin approval for each change, unless you switch that off in Settings. A block stops the program's own traffic. Windows still does name lookups and background downloads for it.
- **Cap uploads.** Set how fast one app may upload, from 64 Kbps up, with a chip next to its name. It uses a Windows traffic rule, so there is no driver, and downloads are not limited. The cap also covers what the app sends to your local network. Uploads Windows makes on an app's behalf in the background (BITS) are not capped. It asks for admin approval the same way a block does.
- **Set times.** A block or a cap can apply only between two times on the days you choose, such as overnight. The service follows the PC's own clock. While the service is stopped, limits stay as they were.
- **Quotas.** A block or a cap can wait until the app has used an amount you set, in a day or a month, then apply until the next one starts.
- **Unsigned programs are marked.** A new-app alert says when the program carries no publisher's signature, or has changed since it was signed. Windows checks it on the PC.
- **Network settings watch.** An alert when a DNS server set by hand, a proxy or a hosts file line appears that this PC has not had before. Sluice reads them on the PC and asks nothing of the network.
- **Limit profiles.** Keep your limits as a set, such as Home or Phone hotspot, and switch by hand or when that network is joined.
- **See which service.** Windows runs many services as `svchost`. Connections names each one by the services it runs, and groups them apart.
- **Look-alike Wi-Fi.** Turn it on in Settings to be told when you join a network by the name of one you know as secured, but without security. Windows needs location access for desktop apps for this.
- **Listed hosts.** Download a list of ad and malware hosts in Settings, and Connections and Traffic mark what is on it. Nothing is blocked.
- **Countries.** Download the country list in Settings and Connections shows where each address is. It is looked up on your PC.
- **Ping a connection.** Click **Ping** on a connection to see how far away that server is.
- **Ping and dropout log.** Turn it on to see your ping, the pings lost and each dropout of the last day, with whether your router still answered.
- **Block new programs.** Off unless you switch it on in Settings. A program that goes online for the first time is then blocked until you press Unblock in Alerts. The block lands within a minute of the first connection, not before it. What comes with Windows is let through, and so is everything Sluice saw during its first day.
- **Lockdown.** One button cuts every program off from the network, and it stays cut off, after a restart too, until you restore it. Windows asks for admin approval like for a block. To restore it without the app, run `sluiced limit lockdown off` from an administrator terminal. It works even when the service is stopped. If you remove the two **Sluice lockdown** rules in Windows Firewall by hand instead, run that command too, or the service puts them back.
- **What caused a spike.** Click a moment on the Traffic graph and the lists below show the apps, hosts and traffic types of just then.
- **Connections.** Every open TCP connection and UDP flow, grouped by app, with its state and remote address. Search, sort, and filter by protocol or by internet versus local traffic.
- **Traffic history.** Usage by app, by remote host and by type of traffic over the last 5 minutes up to a year, with an internet-versus-local split. Drag the time scrubber to zoom, click an app, host or type to filter, and export what you see to CSV.
- **New devices.** On a network you have marked as private in Windows, Sluice lists a device it has not seen there before, once it has watched the network for a few hours. It reads what Windows has already heard and sends nothing. The notification is off until you switch it on.
- **Data plan.** Set a monthly allowance, the day it resets and the hour. Sluice counts your internet use for the cycle, says when it will run out, and notifies you at 50%, 80% and 100%. Off until you switch it on. Notifications may not show from the portable ZIP.
- **Alerts.** A notification the first time a program uses the internet, and when an app sends far more than it usually does, with **Block** beside it. A weekly summary of your internet use and the apps behind it. Each can be switched off, and an app can be silenced.
- **Long memory.** Per-minute detail is kept for 31 days and per-day totals for 2 years, in a local database.
- **Settings.** Check, start, stop, repair or remove the background service, follow Windows' light or dark theme (or pick one), show speeds in bits or bytes, and open Sluice when you sign in.
- **A command line.** `sluice top` prints the same live per-app rates in a terminal, and `sluice top --json` prints one JSON line per update for scripts. `sluice history` prints what was used by app, host, traffic type or time, as a table, CSV or JSON, for example `sluice history --range 7d --by hosts --csv`.
- **Light and private.** Closing the window frees it completely. A small icon stays next to the clock, and you can turn that off. There is no account, no cloud and no telemetry, and your history never leaves your machine. Sluice goes online only to check for updates, and only if you click **Check for updates** or switch on **Check when Sluice opens** (off by default). That request asks GitHub for the list of releases, so GitHub sees your IP address, as with any web request.
- **A command line.** `sluice top` prints the same live per-app rates in a terminal, and `sluice top --json` prints one JSON line per update for scripts.
- **Light and private.** Closing the window frees it completely. A small icon stays next to the clock, and you can turn that off. There is no account, no cloud and no telemetry, and your history never leaves your machine. Sluice goes online only for what you ask of it. It checks for updates if you click **Check for updates** or switch on **Check when Sluice opens**. That request asks GitHub for the list of releases, so GitHub sees your IP address, as with any web request. And with **Watch the connection** on, it pings your router and 1.1.1.1, a Cloudflare server, every 5 seconds. The **Ping** button on a connection sends three pings to that address. Lists you download in Settings come from GitHub.
- **Open source.** GPLv3. Read every line and build it yourself.

## Install

**You need** Windows 10 or 11 (64-bit) and the permission to approve one administrator prompt.

### Option 1: the installer (recommended)

1. Open the [latest release](https://github.com/nureka-rodrigo/Sluice/releases/latest) and download `Sluice_<version>_x64-setup.exe`.
2. Run it. Windows may say **"Windows protected your PC"**, because the download is not code signed yet. Choose **More info**, then **Run anyway**. (Check the download first if you like, see [Verify your download](#verify-your-download).)
3. Approve the administrator prompt. This happens **once**, because Sluice installs a small background service that can see which app is using the network. The Sluice window itself never runs as administrator.
4. Finish the wizard. Sluice installs to `C:\Program Files\Sluice`, adds a **Sluice** entry to the Start menu and starts the service. If WebView2 is missing, the installer downloads it, so you need an internet connection only in that case.
5. Open **Sluice** from the Start menu. Live numbers appear within a few seconds.

### Option 2: the portable ZIP

1. Download `Sluice_<version>_x64-portable.zip` from the latest release and unpack it anywhere.
2. On Windows 10, install the [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) first. Windows 11 includes it.
3. Run `sluice-app.exe`. A banner offers to **Set up** the background service. Click it and approve the one administrator prompt. If you decline, nothing is installed and the banner stays so you can try again later.

Use the installer **or** the portable ZIP, not both. Both put the service in `C:\Program Files\Sluice`.

### Check that it works

In Sluice, open **Settings**. The Service card should say the service is running. If the app shows a banner saying the service is stopped or missing, click **Start** or **Set up** on it, or use **Repair** in Settings.

### Update

Run the newer `Sluice_<version>_x64-setup.exe` over the old one. It upgrades in place and keeps your history. Installing an older version over a newer one is refused, because an older Sluice may not understand newer history.

### Uninstall

Open **Settings**, then **Apps**, then **Installed apps**, find **Sluice** and choose **Uninstall**. Uninstalling lifts every block and upload cap. By default your history and settings are kept, and a reinstall brings them back. Tick **Also delete my history and settings** to remove them too. History lives in `C:\ProgramData\Sluice`, which only administrators can open.

If you used the portable ZIP, open Sluice's **Settings** and use the Service card's **Uninstall** to remove the service, then delete the unpacked folder and `C:\Program Files\Sluice`.

### Verify your download

The downloads are **not code signed yet**, so check them. Each release has a `SHA256SUMS.txt` and build attestations.

```powershell
Get-FileHash .\Sluice_<version>_x64-setup.exe -Algorithm SHA256
# the hash must match the line for that file in SHA256SUMS.txt from the same release

gh attestation verify .\Sluice_<version>_x64-setup.exe --repo nureka-rodrigo/Sluice
# proves the file was built by this repository's release workflow (needs the GitHub CLI)
```

Do the same for the ZIP if you use it. Code signing is planned.

## Build from source

Requirements: Windows 10/11, [rustup](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools with the "Desktop development with C++" workload, Node.js 22+ and pnpm 10.

```powershell
git clone https://github.com/nureka-rodrigo/Sluice
cd Sluice
pnpm install    # front-end packages and git hooks
cargo build     # daemon, CLI, libraries
cargo test
pnpm app:dev    # GUI only, with demo data and no service
pnpm dev:live   # service + GUI in one step, one admin prompt
```

To build the same installer and portable ZIP the releases use, run `scripts\package-release.ps1`. It writes them to `target\release\dist`.

<details>
<summary>Repository layout</summary>

```
crates/sluice-core          types, Capture/Limiter traits, rate engine
crates/sluice-store         SQLite history and rollups
crates/sluice-ipc           daemon <-> client protocol
crates/sluice-capture-win   ETW + Win32 connection tables
crates/sluice-limit-win     blocking with Windows Firewall, upload caps with Windows QoS
crates/sluice-*-linux       Linux backends (stubs for now)
crates/sluice-daemon        sluiced, the privileged service
crates/sluice-cli           sluice, scriptable CLI with JSON output
app/                        Tauri 2 + SolidJS desktop app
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
