# Maintaining Sluice

## Branches

Trunk-based. `main` is the only long-lived branch and is always releasable.
Work happens on short-lived branches (`feat/…`, `fix/…`, `docs/…`) merged by squash PR.
release-please owns `release-please--branches--main`; do not push to it by hand.

There is deliberately no `dev` or release branch. release-please keeps one open release PR that gathers the changelog and the next version, so changes already accumulate without a second branch, and merging that PR is the "release now" decision. A `dev` branch would add a merge-back after every release, would need merge commits (so no linear history on `main`) and would gate each release twice. Revisit this only if there are several maintainers or a long stabilisation period before a release. A hotfix for an older release branches from its tag.

## Repository rules (rulesets)

Created with `gh api` (see "Recreate the rulesets" below).

**`main` ruleset** (branch, default branch):
- changes only through pull requests, squash merge only
- required status checks: `CI OK`, `Conventional Commit title`; branch must be up to date
- conversations must be resolved before merge
- no force pushes, no deletion, linear history
- 0 required approvals while there is one maintainer; raise to 1 when a second maintainer joins

**`release tags` ruleset** (tags `v*`): no deletion, no update, no force push. Only release-please creates them.

Repository settings: squash merge only, squash commit title = PR title, squash commit message = PR description (one short paragraph, see CONTRIBUTING), delete branches after merge, Discussions on, private vulnerability reporting on.

### Recreate the rulesets

```sh
gh api repos/nureka-rodrigo/Sluice/rulesets               # list
gh api -X POST repos/nureka-rodrigo/Sluice/rulesets --input .github/rulesets/main.json
gh api -X POST repos/nureka-rodrigo/Sluice/rulesets --input .github/rulesets/release-tags.json
```

## Releasing

**The release PR is the gate, and a person always merges it.** Sluice installs a service that runs as LocalSystem, the installers are unsigned for now, and the `v*` tag ruleset makes a bad tag permanent. So nothing auto-merges the release PR and nothing publishes without that one click. Everything else is automatic.

**First release (`v0.1.0`), by hand.** The Release workflow runs only when started manually, so no release PR sits open to be merged by mistake.

1. Merge PRs with Conventional Commit titles into `main`.
2. Run **Actions > Release > Run workflow**. release-please opens or updates a PR named `chore: release X.Y.Z`. It bumps `version.txt`, `Cargo.toml`, `app/package.json`, `app/src-tauri/tauri.conf.json`, syncs `Cargo.lock`, and writes `CHANGELOG.md`.
3. When ready, review and squash-merge that PR.
4. Run **Release** again. It tags `vX.Y.Z`, creates the GitHub Release and builds and attaches the assets.

**Every release after that.** Add `push: branches: [main]` back to the workflow's `on:` so the release PR is opened and kept current on every merge to `main`. Then a release is just step 3, merging the release PR. A merge that contains only `docs`, `ci` or `chore` commits opens no release PR.

**Release pipeline (PR 5, not built yet).** Today the workflow publishes the release first and then builds `*.exe` and `*.msi` files. The target is:
- the assets (the NSIS setup `Sluice_<version>_x64-setup.exe`, the portable ZIP, `SHA256SUMS.txt` and build provenance attestations) attach to a **draft** GitHub Release, so a failed build is fixed before anything is public
- the draft is published once the assets are good
- NSIS only, since the MSI target was dropped

The first release is `v0.1.0` (`initial-version` in `release-please-config.json`). Tags have no component prefix, so the `release tags` ruleset (`v*`) protects them.

Version rules before 1.0: `feat` → minor, `fix`/`perf` → patch, breaking → minor. Force a version by adding `Release-As: 1.0.0` in a commit body.

## One-time setup: release GitHub App

PRs and tags created with the default `GITHUB_TOKEN` do not trigger workflows, so CI would never run on release PRs. A small GitHub App fixes that.

1. GitHub → Settings → Developer settings → GitHub Apps → **New GitHub App**.
   - Name: e.g. `sluice-release-bot`. Homepage: the repo URL. Webhook: **off**.
   - Repository permissions: **Contents: Read and write**, **Pull requests: Read and write**, **Metadata: Read**.
   - Where can it be installed: **Only on this account**.
2. Create it, note the **App ID**, then **Generate a private key** (downloads a `.pem`).
3. **Install App** → only the `Sluice` repository.
4. In the repo → Settings → Secrets and variables → Actions:
   - Variable `RELEASE_APP_ID` = the App ID
   - Secret `RELEASE_APP_PRIVATE_KEY` = full contents of the `.pem`
5. Delete the local `.pem` once stored.

Until this is done the Release workflow fails at "Get GitHub App token"; nothing else is affected.

## Code signing (later)

Installers are unsigned for now, so SmartScreen warns. Options: SignPath Foundation (free for OSS), Azure Trusted Signing, or a certificate. Wire it into `build-windows` in `.github/workflows/release.yml`.

## Dependencies

Dependabot opens weekly grouped PRs (cargo, npm, GitHub Actions) with `build`/`ci` commit prefixes, so they do not trigger releases. `cargo-deny` in CI checks licences and advisories.
