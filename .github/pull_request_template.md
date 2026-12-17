<!--
PR title must be a Conventional Commit, e.g. "feat(daemon): stream snapshots over IPC".
It becomes the squash-merge commit and decides the next version.
-->

## What and why

<!-- What does this change, and why is it needed? Link issues: Closes #123 -->

## How it was tested

<!-- Commands run, manual checks, screenshots for UI changes. -->

## Checklist

- [ ] `cargo fmt`, `cargo clippy -D warnings` and `cargo test` pass
- [ ] Front end builds (`pnpm app:build`) if UI changed
- [ ] No telemetry or network calls home added
- [ ] No latency added to uncapped (game) traffic
- [ ] Docs updated if behaviour changed
