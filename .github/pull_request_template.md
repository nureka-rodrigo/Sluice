<!--
PR title must be a Conventional Commit, e.g. "feat(daemon): stream snapshots over IPC".
It becomes the squash-merge commit title and decides the next version.

This description becomes the squash-merge commit body. Replace this comment with one short
paragraph of plain prose saying what changed and why, and anything you did not verify. No
headings, lists or checklists. To close an issue, add "Closes #123" at the end of the paragraph.

Before opening: `cargo fmt`, `cargo clippy -D warnings` and `cargo test` pass, the front end
builds if the UI changed, and nothing adds telemetry, network calls home or latency to
uncapped (game) traffic. CI checks most of this.
-->
