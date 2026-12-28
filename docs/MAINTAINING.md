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

**The release PR is the gate, and a person always merges it.** Sluice installs a service that runs as LocalSystem (as root on Linux), the installers and packages are unsigned, and the `v*` tag ruleset makes a bad tag permanent. So nothing auto-merges the release PR and nothing publishes without that one click. Everything else is automatic.

**First release (`v0.1.0`), by hand.** The Release workflow runs only when started manually, so no release PR sits open to be merged by mistake. `v0.1.0` is **unsigned**: the README tells people to check the hash and the attestation. So is every release since.

1. Merge PRs with Conventional Commit titles into `main`.
2. Run **Actions > Release > Run workflow**. release-please opens or updates a PR named `chore: release X.Y.Z`. It bumps `version.txt`, `Cargo.toml`, `app/package.json`, `app/src-tauri/tauri.conf.json`, syncs `Cargo.lock`, and writes `CHANGELOG.md`.
3. When ready, review and squash-merge that PR.
4. Run **Release** again. release-please creates a **draft** GitHub Release (there is no tag yet). The run that creates the draft opens no release PR, so a "release 0.1.0" PR must not appear after it. Then the Windows job builds from the release commit and attaches `Sluice_<version>_x64-setup.exe`, `Sluice_<version>_x64-portable.zip` and `SHA256SUMS.txt`, with build provenance attestations. The Linux packages are built at the same time, and once the Windows files are there `Sluice_<version>_amd64.deb` and `Sluice-<version>-1.x86_64.rpm` are attached and added to `SHA256SUMS.txt`, which then has four lines. If the release shows up as published and not as a draft, stop and tell the maintainer, because the `draft` setting did not take.
5. Run the checklist below on the draft's own files, then **publish the draft**. Publishing creates the `vX.Y.Z` tag, which can never be moved or deleted afterwards.

**An unpublished draft blocks the next Release run.** A draft has no tag, so release-please could not see it as the last release and would build the next release PR from the wrong base. The workflow fails at the start with a clear message. Publish the draft or delete it first.

**Before publishing the draft.**
- Download the setup file from the draft, check its hash against `SHA256SUMS.txt` and run `gh attestation verify` on it.
- Install it on a real machine, and check that the service is running and the app shows live data.
- Run an interactive upgrade over an older install and check that history and "Open Sluice when I sign in" survive.
- Uninstall with the history box unticked, then again with it ticked.
- Unpack the portable ZIP on a machine that has no service and check that the window offers Set up.
- Install the `.deb` on a real Ubuntu or Debian PC, over the version before as well, and check that the service is running, the app shows live data and history survives. Then remove it. CI does this on virtual machines, and for the `.rpm` on Fedora in a container, which has neither Fedora's own kernel nor SELinux.

**If a release run fails**
- Build failed and the code is fine: **Re-run failed jobs**. release-please's outputs are kept and only the build repeats. If only the Linux part failed, the Windows files stay as they are. (Do not use "Re-run all jobs", because the guard sees the draft and stops.)
- The release-please job itself failed after it created the draft, so the build never ran, and the code is fine: delete the draft (no tag exists, so nothing permanent is lost), remove the `autorelease: tagged` label from the merged release PR and add `autorelease: pending`, then run Release again. release-please creates the release again.
- The build fails for a reason in the code: delete the draft, then land the fix on `main` in a commit whose body has `Release-As: X.Y.Z` with the version you want. Without it release-please cannot see the deleted draft, falls back to `initial-version` with the whole history, and proposes a wrong version. Read the new release PR's changelog by hand before merging it.

**Every release after the first.** Add `push: branches: [main]` back to the workflow's `on:` so the release PR is opened and kept current on every merge to `main`. Then a release is just merging the release PR and publishing the draft. A merge that contains only `docs`, `ci` or `chore` commits opens no release PR.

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

## Code signing

Installers are unsigned, so SmartScreen warns, and no signing is scheduled. It would take a paid certificate that allows commercial use, or Azure Artifact Signing (formerly Trusted Signing), which accepts individuals only in the United States and Canada. Wire it into `build-windows` in `.github/workflows/release.yml`.

## Pictures of the app

The pictures in `docs/images` show the made-up PC of the demo, so nobody's traffic is in them. The demo draws a letter for each program, while the pictures show the program's real icon. To take one again:

1. In `app/src/demo/start.ts`, let `icon()` return the program's own icon as a data URL while you take pictures. Leave that change and the icon files out of the commit, as the icons belong to their makers.
2. Run `pnpm --filter sluice-app dev` and open `http://localhost:1420/?look=mode:light` in Chrome. The address also picks a state (`?demo=stopped`), a theme (`&look=theme:dusk,mode:dark`) or the small window next to the clock (`&popup`). The top of `app/src/demo/start.ts` lists them all.
3. In the developer tools turn on the device toolbar, set it to 1280 × 800 (440 × 500 for the small window) with a pixel ratio of 2, and choose **Capture screenshot**.
4. Save it as WebP under the name it has now.

`gate.gif` is a recording of eight seconds at 10 frames a second, as GitHub lets people pause a GIF.

## The logo

An S cut from one block, whose upper end is a gate. Blue `#1A7CC1`, gate `#D41F7D`. Both stand out on a light and on a dark taskbar. The name beside it is Geologica at weight 600, as outlines.

- `docs/images/logo-light.svg` and `logo-dark.svg` are the mark with the name, for light and dark pages.
- `app/src-tauri/icons/source` holds the drawings behind the icon files. 16, 20, 24, 32 and 48 px have one each, fitted to whole pixels. All other sizes come from `256.svg`. `tauri icon` makes every size from one drawing, so the small ones would get blurred edges.
- `header.bmp` (150 × 57) and `sidebar.bmp` (328 × 628) in `app/src-tauri/windows` are the pictures of the setup.

## Dependencies

Dependabot opens weekly grouped PRs (cargo, npm, GitHub Actions) with `build`/`ci` commit prefixes, so they do not trigger releases. `cargo-deny` in CI checks licences and advisories.
