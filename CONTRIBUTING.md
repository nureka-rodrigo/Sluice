# Contributing

Thanks for helping. Sluice is GPLv3; by contributing you agree your work is released under it.

## Ground rules

- **No telemetry, no network calls home.** Sluice is local-only.
- **The daemon is privileged.** Validate every IPC message, never trust a client, keep it least-privilege.
- **Never add latency to uncapped traffic.** Games must not pass through Sluice.
- **Stay light.** The daemon budget is under 30 MB RAM and under 1% CPU when idle.

## Before opening a pull request

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd app; pnpm build
```

Add a line under `[Unreleased]` in `CHANGELOG.md` for user-visible changes.

## Commit messages

[Conventional Commits](https://www.conventionalcommits.org/): `feat(core): ...`, `fix(daemon): ...`, `docs: ...`.
