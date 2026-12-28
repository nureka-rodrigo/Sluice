# Contributing to Sluice

Thanks for helping. Sluice is licensed under GPL-3.0; by contributing you agree your work is released under the same licence. Please follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ground rules

- **No telemetry, no network calls home.** Sluice is local-only. It goes online only when the user asks: for an update check, for the connection watch's pings, for the pings of one address, or to download a list.
- **The daemon is privileged.** Validate every IPC message, never trust a client, keep least privilege.
- **Never add latency to uncapped traffic.** Uncapped apps, games and calls included, must not pass through Sluice.
- **Stay light.** The daemon budget is under 30 MB RAM and under 1% CPU when idle.
- **Security issues go through private reporting**, never public issues. See [SECURITY.md](SECURITY.md).

## Getting set up (Windows 10/11)

1. Install [rustup](https://rustup.rs) (stable, MSVC) and Visual Studio Build Tools with the **Desktop development with C++** workload.
2. Install Node.js 22+ and pnpm 10 (`corepack enable` picks the version from `package.json`).
3. Clone and install:

   ```powershell
   git clone https://github.com/nureka-rodrigo/Sluice
   cd Sluice
   pnpm install          # front-end packages + git hooks (husky)
   cargo build
   cargo test
   pnpm app:dev          # run the GUI
   pnpm dev:live         # build and start sluiced elevated (one UAC prompt), then run the GUI
   ```

`pnpm dev:live` (or double-clicking `scripts\dev.cmd`) is the quick way to see live data: the service needs administrator rights, the GUI does not. The GUI runs as you; the service stops when the GUI closes. Its logs are in `target\dev\`. An installed Sluice service is paused for the session and started again afterwards. Settings shows it as stopped meanwhile, so do not press Start or Repair there.

`pnpm --filter sluice-app dev` shows the GUI in a browser at `http://localhost:1420`, with a made-up PC and no service. `?demo=stopped` and others in the address pick a state to look at. They are listed at the top of `app/src/demo/start.ts`.

## Getting set up (Linux)

1. Install [rustup](https://rustup.rs) (stable), Node.js 22+, pnpm 10, `clang`, the headers of libbpf (`libbpf-dev` on Debian and Ubuntu, `libbpf-devel` on Fedora), and [what Tauri needs](https://v2.tauri.app/start/prerequisites/#linux).
2. Clone, then:

   ```sh
   pnpm install
   cargo build -p sluice-daemon -p sluice-cli
   cargo test --workspace --exclude sluice-capture-win --exclude sluice-limit-win
   sudo ./target/debug/sluiced      # the service, in a terminal of its own
   pnpm app:dev                     # the GUI, as you
   ```

The tests that need root and real traffic are marked `ignored`. CI runs them, and `.github/workflows/ci.yml` shows how. To build the packages, run `cargo build --release -p sluice-daemon -p sluice-cli` and then `pnpm --filter sluice-app tauri build`.

How Linux differs, and why, is in `docs/superpowers/specs/2026-12-28-linux-design.md`. What only reads text or bytes stays free of `cfg(target_os = "linux")`, so that its tests run on Windows too.

## Workflow

`main` is protected: nobody pushes to it directly, maintainers included.

1. Open or pick an issue. For bigger changes, agree on the approach in the issue first.
2. Fork, or create a branch in this repo named `type/short-description`, e.g. `feat/etw-capture`, `fix/ipc-frame-limit`, `docs/readme-install`.
3. Commit using [Conventional Commits](#commit-messages). The `commit-msg` hook checks the format.
4. Push and open a pull request against `main`. Fill in the template.
5. CI must pass (`CI OK` and `Conventional Commit title`). A maintainer reviews.
6. The PR is **squash-merged**. Its title becomes the commit on `main`, so it must be a Conventional Commit too.

Keep PRs focused: one logical change each. Rebase on `main` when it moves; do not merge `main` into your branch.

## Commit messages

```
type(optional-scope)!: short summary in the imperative

One short paragraph of plain prose: what changed and why.
```

The body is a single short paragraph. Do not use lists, headings or sections (no "What", "Testing" or "Checklist"), and do not add trailers such as `Co-authored-by`. If something was not verified, say so in the paragraph. The only allowed footers are `BREAKING CHANGE: ...` and `Release-As: x.y.z`, which release-please reads.

The pull request description becomes the squash-merge commit body, so the same rule applies to it. Commits made by bots (Dependabot, release-please) are left as they are.

| Type | Use for | Version effect |
|---|---|---|
| `feat` | a user-visible feature | minor |
| `fix` | a bug fix | patch |
| `perf` | a performance improvement | patch |
| `docs`, `refactor`, `test`, `build`, `ci`, `chore`, `style` | everything else | none |
| `!` after the type, or a `BREAKING CHANGE:` footer | an incompatible change | major (minor before 1.0) |

Scopes are crate or area names: `core`, `store`, `ipc`, `capture`, `limit`, `daemon`, `cli`, `app`, `installer`, `deps`.

## Git hooks

`pnpm install` installs [husky](https://typicode.github.io/husky/) hooks:

| Hook | Runs |
|---|---|
| `commit-msg` | Conventional Commit check |
| `pre-commit` | `cargo fmt --all -- --check` |
| `pre-push` | `cargo clippy -D warnings`, `cargo test`, front-end build |

CI runs the same checks, so skipping hooks only moves the failure to CI.

## Code style

- Rust: `rustfmt` defaults (see `rustfmt.toml`), `clippy` clean with `-D warnings`. No `unwrap()` in the daemon outside tests.
- TypeScript: `strict` mode; keep UI logic thin, the daemon owns the data.
- Tests: new behaviour comes with tests. Unit tests live next to the code (`#[cfg(test)]`).
- OS-specific code stays in the backend crates behind `cfg(target_os)`; `sluice-core` never calls OS APIs.

## Releases

Versions follow [Semantic Versioning](https://semver.org/) and are automated with release-please. Pull requests target `main`, and there is no separate development branch. You never edit version numbers or `CHANGELOG.md` by hand: a maintainer decides when to release by merging the release PR that release-please keeps open. Details for maintainers: [docs/MAINTAINING.md](docs/MAINTAINING.md).
