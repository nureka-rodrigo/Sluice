# Sluice v1 design decisions

Date: 2026-12-16. Source: interview on top of `docs/Bandwidth Monitor Plan.md`. This file records what was decided; the plan remains the technical reference.

## Intent

A per-app network monitor and limiter for Windows that beats GlassWire and NetLimiter on four things: **lighter**, **better looking**, **more capable**, **more trustworthy**. Built as a product that may be sold, while staying fully open source.

## Who it is for

Gamers and home power users. Typical jobs:
- "Something is eating my bandwidth while I play. What is it?"
- "Stop Steam / Windows Update / OneDrive from hogging the line while I game or stream."
- "How much did each app use today and this month?" (including people on data caps that reset at a fixed time)

## Decisions

| Topic | Decision |
|---|---|
| Business model | Fully open source; revenue from signed builds and support. No licence keys in code |
| Licence | GPL-3.0-only (WinDivert's LGPLv3 is compatible) |
| Platforms | Windows 10/11 x64 first. Linux backends stay compiling stubs; real Linux work starts after Windows v1 |
| v1 public release | Live per-app monitoring, connections view, history, QoS **upload** caps, block toggle. No kernel driver |
| v1.x, in order of value | WinDivert as an optional install component (download caps), Game mode, limit presets and schedules, per-app ping/latency, data quotas with reset time |
| Footprint | `sluiced` idle with ~50 active apps: under 30 MB RAM, under 1% CPU. Closing the window destroys the webview; the tray stays light |
| UI stack | Tauri 2 + SolidJS + TypeScript + uPlot |
| Repo | Public on GitHub from day one |

## Rules that follow from the audience

1. **Sluice never adds latency to uncapped traffic.** With WinDivert, divert only packets of apps that have a cap (filter built from their flows); uncapped apps, including games, never pass through user mode.
2. **Anti-cheat compatibility is a release gate for WinDivert.** Lag-switch tools use WinDivert and some anti-cheats have flagged it. Test next to Vanguard, Easy Anti-Cheat, BattlEye and FACEIT before shipping it; keep it optional and off by default.
3. **Local only.** No telemetry, no account, no network calls home. Optional lookups (GeoIP, reputation) are opt-in.

## Anti-goals (failure even if it works)

- Sluice raises ping or jitter in games.
- A heavy background footprint (the main complaint about GlassWire).
- A dated or cluttered UI.
- Any hidden data collection.

## Approaches considered for Windows limiting in v1

| Approach | Trade-off | Verdict |
|---|---|---|
| QoS policies (no driver) | Upload only, coarse, but no driver, no anti-cheat risk | **v1** |
| WinDivert (bundled signed driver) | Upload and download; driver, antivirus and anti-cheat risk; user-mode packet path | v1.x, optional |
| Custom WFP callout driver | Best control; kernel code and EV signing cost | Not planned |

## Left to the builder

- IPC encoding stays JSON until size matters, then MessagePack.
- App grouping by normalised executable path; service hosts (`svchost.exe`) need service-name splitting later.
- Exact retention defaults for history (per-minute vs per-day rows).
- Tray implementation: Tauri tray in the GUI process with no window, or a separate tiny tray process; pick whichever meets the footprint budget.
