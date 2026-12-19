# Release pipeline (phase 6, PR 5)

Date: 2026-12-19. Status: written and checked by a fresh reviewer, waiting for the user's approval. The approach was agreed in conversation: unsigned `v0.1.0` now, signing later through SignPath Foundation, and `v1.0.0` as the first signed release.

## Intent

Cut the first public release, `v0.1.0`, so that anyone can download the installer or the portable ZIP, verify it, and install it. The pipeline must build exactly what CI already tests, and a failed build must never leave a public release or a permanent tag behind.

## Goals

- `Sluice_<version>_x64-setup.exe` (the NSIS installer from PR 4), `Sluice_<version>_x64-portable.zip` and `SHA256SUMS.txt` attached to a GitHub Release.
- Build provenance attestations for the setup file and the ZIP.
- The release is a draft until a person publishes it. Publishing creates the `vX.Y.Z` tag.
- The release packaging is tested on every pull request, not first at release time.
- README and `docs/MAINTAINING.md` say how to download, verify and release.

## Non-goals

- Code signing. It is a later PR, see "Signing later". `v0.1.0` is unsigned and the README says so.
- Version resources on `sluiced.exe` and `sluice.exe` (SignPath needs them, so they go with the signing PR).
- Automatic releases on every merge to `main`. The workflow stays `workflow_dispatch` only until `v0.1.0` is out, then the push trigger comes back (already described in `docs/MAINTAINING.md`).
- Linux packages, winget, the Tauri updater and `latest.json`.
- An MSI. NSIS only.

## Anti-goals

- A release that is public before anyone has looked at the assets.
- A permanent `v*` tag for a build that failed. The tag ruleset forbids deleting or moving tags.
- A release workflow that only runs at release time with logic nobody has run before.

## Constraints

- `main` is PR-only, squash-only. The release PR is merged by a person and never auto-merged (the service runs as LocalSystem and tags are permanent).
- release-please owns versions and `CHANGELOG.md`. Nothing edits them by hand.
- The installer is only meaningful when built by `scripts/build-installer.ps1`, because that adds the `sluiced` and `sluice` sidecars, the hooks and per-machine mode through `tauri.installer.conf.json`. A plain `tauri build` makes an installer without the service.
- The download window rule is about the maintainer's own data, not CI, so it does not apply.

## Approaches

1. **Keep `tauri-action` and add sidecars to it.** Smallest diff, but it uploads to a published release before anything is checked, cannot take the second Tauri config cleanly, and the packaging logic lives only in YAML that nothing runs before a release.
2. **Scripts do the work, the workflow is thin (chosen).** `scripts/package-release.ps1` builds the installer through `build-installer.ps1`, makes the ZIP and the checksums. The release workflow checks out the right commit, runs the script and uploads. CI runs the same script on every PR, so the packaging is tested early. Costs one more script.
3. **Sign now.** Would block `v0.1.0` on SignPath's review, which has no stated turnaround and can be refused. Rejected for now, and signing slots into approach 2 later.

## Design

### `scripts/package-release.ps1 [-Version x.y.z] [-SkipBuild]`

Writes everything into `target/release/dist/`:

- `Sluice_<version>_x64-setup.exe`: the output of `scripts/build-installer.ps1` (not rebuilt with `-SkipBuild`, so CI can reuse the installer it already built).
- `Sluice_<version>_x64-portable.zip`: a flat ZIP with `sluice-app.exe`, `sluiced.exe`, `sluice.exe`, `THIRD-PARTY-NOTICES.md`, `LICENSE` and a short `README.txt` saying it needs the WebView2 runtime and that the first start offers to set up the background service. The first-run setup from PR 2 finds `sluiced.exe` next to the app.
- `SHA256SUMS.txt`: `sha256sum`-compatible lines (lowercase hash, two spaces, file name) for the setup file and the ZIP.

It then checks its own output and fails loudly: the ZIP lists exactly the expected entries, none is empty, and every line of `SHA256SUMS.txt` matches the file.

### `release.yml`

- `release-please-config.json` gets `"draft": true`. release-please then creates a draft GitHub Release and the tag is created only when a person publishes it.
- The Windows build job runs when a release was created. It checks out the release `sha` output, not the tag name, because a draft has no tag yet. It sets up the same toolchain as the CI `installer` job, runs `package-release.ps1`, attests the setup file and the ZIP with `actions/attest-build-provenance`, and uploads the three files to the draft.
- The separate `checksums` job and the old CLI/daemon zip go away. The checksums are made in the same job, and the CLI is inside the portable ZIP.
- If the build fails, "Re-run failed jobs" keeps release-please's outputs and retries only the build. The draft is never deleted to retry, because the release PR is already marked as released and release-please could not recreate it.
- release-please runs as two steps. The first creates the release and is told not to open a release PR. The second opens or updates the release PR and runs only when the first made no release. One step doing both would, in the run that creates the draft, also open a bogus "release 0.1.0" PR built from the whole history, because release-please cannot see a draft (it has no tag). The Cargo.lock sync steps stay, and key off the second step's PR.
- The write token reaches only the upload step, and the build job's checkout does not persist credentials, so build scripts and proc macros never see it.
- **Guard.** Before release-please runs, a step lists the repository's releases and fails with a clear message if an unpublished draft exists. A draft has no tag yet, so release-please could not see it as the last release and would build the next release PR from the wrong base. The rule is therefore "publish or abandon the draft before the next Release run". The draft's target is the release commit (release-please sets it from the release SHA), so publishing later tags that commit and not whatever `main` is by then.
- **No forced tag.** `force-tag-creation` stays off. It would create the tag with the draft, and a tag for a build that failed can never be removed.

### CI

The existing `installer` job runs `package-release.ps1 -SkipBuild` straight after it builds the current-version installer and before it builds the patch-higher one, so the ZIP holds the same app build as the setup file it sits beside. The job's two-installer version logic is otherwise unchanged. The release job rebuilds from the release commit on a fresh runner and does not run `installer-check.ps1` again, because CI already tested that content on the pull request and `main` requires branches to be up to date. The pre-publish checklist installs the real draft asset by hand, which covers the gap.

### Documentation

- README: use the installer **or** the portable ZIP, not both. The portable app's Set up copies `sluiced.exe` into `Program Files\Sluice`, the installer's own folder, so an older portable download could overwrite a newer installed service, and removing the service from the portable app leaves files that no uninstaller owns. Making the two coexist would be a code change and is not part of this PR. The ZIP's `README.txt` says the same.
- README: correct file names (`Sluice_` capital S, from Tauri's product name), how to verify with `Get-FileHash` and `gh attestation verify`, the SmartScreen warning for the unsigned file and what "More info, Run anyway" means, the WebView2 note for the ZIP, and no claim of signing.
- `docs/MAINTAINING.md`: the publish-the-draft step and a short checklist to run before publishing (install on a real machine, run the interactive upgrade and uninstall pages, check the checksum file against the assets).
- The v1 design's asset table uses the real file names and drops the MSI.

### If a release run fails

- Build failed, same commit is fine: **Re-run failed jobs**. release-please's outputs are kept and only the build repeats.
- The release-please job itself failed after it created the draft, so the build never ran, and the code is fine: delete the draft (no tag exists, so nothing permanent is lost), remove the `autorelease: tagged` label from the merged release PR and add `autorelease: pending`, then run Release again.
- The build fails for a reason in the code: delete the draft and land the fix on `main` in a commit with a `Release-As: X.Y.Z` footer. Without it release-please cannot see the deleted draft and proposes a wrong version. Read the new release PR's changelog by hand.
- Both paths go in `docs/MAINTAINING.md` as a short runbook.

### Releasing `v0.1.0`

1. Merge this PR.
2. Run **Release**. release-please opens `chore: release 0.1.0`.
3. Review and merge it.
4. Run **Release** again. It creates the draft and attaches the assets.
5. Run the checklist, then publish the draft. That creates `v0.1.0`.

## Signing later (a separate PR, not part of this one)

After the user applies to SignPath Foundation and is approved: add version resources (product name `Sluice`, one version) to `sluiced.exe` and `sluice.exe`, sign the inner executables, build the installer from the signed files, sign the installer, and add the README "Code signing policy" section. SignPath is asynchronous and needs a manual approval per request, so it is two submissions per release and not Tauri's `signCommand`. The first signed release is `v1.0.0` (forced with `Release-As: 1.0.0`). The stage split in `package-release.ps1` is kept clean so those steps slot in.

## What is left to the builder

- Exact script parameters and check messages.
- A spike before relying on it: confirm `gh release upload` works on a draft release that has no tag yet, using a throwaway draft that is deleted afterwards. If it does not, upload by release id with `gh api` instead.
- Whether `attest-build-provenance` can take the files from `target/release/dist/` as is.
- The exact guard query for unpublished drafts (`gh release list --json isDraft,tagName`).

## Not verified until the real release

The release workflow end to end, the draft upload, the attestations and the portable ZIP on a clean machine cannot run before a release exists. The packaging script and the ZIP contents are tested in CI on every PR. The spike removes the one assumption about draft uploads.

## Spike result

Run on 2026-12-19 with a throwaway draft release (named `spike-draft-delete-me`, deleted straight afterwards, deleted without `--cleanup-tag`).

- A draft release creates no tag. `git ls-remote --tags origin` showed nothing for it, and the release page URL carried an `untagged-` placeholder.
- `gh release upload <tag_name> <file>` works on a draft with no tag. The file showed up as an asset of the draft (listed through `gh api repos/<owner>/<repo>/releases`, where the draft has `"draft": true` and the `tag_name` it will get when published). So the release job uploads by tag name and needs no release id.
- The guard query is `gh release list --json isDraft,tagName --jq '[.[] | select(.isDraft)] | length'`. It printed `1` while the draft existed and `0` after it was deleted. `gh api repos/<owner>/<repo>/releases --jq '[.[] | select(.draft)] | length'` gave the same answers and is the fallback.
- After deleting the draft there were no releases and no tags left, so deleting an unpublished draft really is harmless.
