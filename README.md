# Sluice

[![CI](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml/badge.svg)](https://github.com/nureka-rodrigo/Sluice/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/license-GPLv3-blue.svg)](LICENSE)
[![Conventional Commits](https://img.shields.io/badge/commits-conventional-fe5196.svg)](https://www.conventionalcommits.org)

**See which app is using your connection, and cap it.** A light, local, open-source per-app network monitor and bandwidth limiter for Windows, built in Rust.

> Status: early development (pre-alpha). Nothing to download yet.

## Why Sluice

- **Light.** The background service targets under 30 MB RAM and under 1% CPU. Close the window and the UI is gone, not hiding.
- **No added lag.** Sluice never routes an uncapped app's packets through itself, so it adds no latency to calls, streams or games.
- **Local and private.** No account, no cloud, no telemetry. Your history stays in a SQLite file on your machine.
- **Open.** GPLv3. Read every line, build it yourself.

## Planned features

| Release | Features |
|---|---|
| v1 | Live per-app upload/download, connections view, usage history (per app, per day) |
| After v1 | Limiting: upload caps per app and block an app |
| v1.x | Download caps (optional driver), Game mode (auto-cap everything else while you play), limit presets and schedules, per-app ping, data quotas with reset time |
| Later | Linux (eBPF), new-app alerts, anomaly detection |

## Download

Releases will appear on the [Releases](../../releases) page.

| Your system | File |
|---|---|
| Windows 10/11 x64 (recommended) | `Sluice_<version>_x64-setup.exe` |
| Windows 10/11 x64, portable | `Sluice_<version>_x64-portable.zip` |

Setup asks for administrator rights **once**, to install the background service that reads per-app network activity. The app itself always runs as a normal user.

Use the installer **or** the portable ZIP, not both. Both put the background service in `C:\Program Files\Sluice`. The portable ZIP also needs the Microsoft Edge WebView2 runtime. Windows 11 includes it, and on Windows 10 you install it first from [Microsoft's WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/). The installer fetches it for you if it is missing.

**The downloads are not code signed yet.** Windows SmartScreen will warn that the publisher is unknown. Choose "More info", then "Run anyway", but only after you have checked the download as below. Signing is planned.

Verify a download (PowerShell):

```powershell
Get-FileHash .\Sluice_<version>_x64-setup.exe -Algorithm SHA256
# the hash must match the line for that file in SHA256SUMS.txt from the same release

gh attestation verify .\Sluice_<version>_x64-setup.exe --repo nureka-rodrigo/Sluice
# proves the file was built by this repository's release workflow
```

## Build from source

Requirements: Windows 10/11, [rustup](https://rustup.rs) (stable, MSVC), Visual Studio Build Tools with the "Desktop development with C++" workload, Node.js 22+ and pnpm 10.

```powershell
git clone https://github.com/nureka-rodrigo/Sluice
cd Sluice
pnpm install    # front-end packages and git hooks
cargo build     # daemon, CLI, libraries
cargo test
pnpm app:dev    # GUI only (no live data without the service)
pnpm dev:live   # service + GUI in one step, one admin prompt
```

## Layout

```
crates/sluice-core          types, Capture/Limiter traits, rate engine
crates/sluice-store         SQLite history and rollups
crates/sluice-ipc           daemon <-> client protocol
crates/sluice-capture-win   ETW + Win32 connection tables
crates/sluice-limit-win     QoS policies (first limiting release), WinDivert (v1.x)
crates/sluice-*-linux       Linux backends (stubs for now)
crates/sluice-daemon        sluiced, the privileged service
crates/sluice-cli           sluice, scriptable CLI with JSON output
app/                        Tauri 2 + SolidJS desktop app
docs/                       plan and design docs
```

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report security issues privately as described in [SECURITY.md](SECURITY.md).

## Support Sluice

Sluice is free and open source, with no ads, telemetry or account. If it helps you, you can support its development:

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/nureka.rodrigo)

## Licence

Copyright (C) 2026 Nureka Rodrigo. Licensed under the [GNU GPL v3](LICENSE).
