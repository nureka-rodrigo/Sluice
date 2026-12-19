# Release Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the Release workflow produce a draft GitHub Release holding the NSIS setup file, a portable ZIP and `SHA256SUMS.txt` with build attestations, using a packaging script that CI also runs on every pull request.

**Architecture:** `scripts/package-release.ps1` builds through `scripts/build-installer.ps1`, makes the portable ZIP and the checksums, and verifies its own output. `release.yml` becomes thin: guard against an open draft, let release-please create a draft release (no tag until a person publishes it), check out the release commit SHA, run the script, attest and upload. CI's `installer` job runs the same script. README and `docs/MAINTAINING.md` describe download, verification and releasing.

**Tech Stack:** GitHub Actions, release-please-action v4, PowerShell 5.1/7, `gh` CLI, `actions/attest-build-provenance`, Tauri 2 NSIS (already wired by PR 4).

**Spec:** `docs/superpowers/specs/2026-12-19-release-pipeline-design.md` (read it first, including "If a release run fails" and "Signing later").

## Global Constraints

- `main` is PR-only and squash-only. The release PR is merged by a person and never auto-merged. Never create a `v*` tag: the `release tags` ruleset forbids deleting or moving tags.
- Do not run the real Release workflow and do not publish anything public. The only thing this plan may create on GitHub is one throwaway **draft** release named `spike-draft-delete-me` in Task 1, deleted in the same task.
- The workflow stays `workflow_dispatch`-only. The push-to-`main` trigger is NOT added in this PR.
- Asset names: `Sluice_<version>_x64-setup.exe` (Tauri's product-name casing), `Sluice_<version>_x64-portable.zip`, `SHA256SUMS.txt`. NSIS only, no MSI. No separate CLI zip.
- The release job rebuilds from the release commit `sha`, never from the tag name (a draft has no tag).
- `force-tag-creation` stays off. Version info on `sluiced.exe` and `sluice.exe` and all code signing are out of scope (a later PR).
- User-facing text (README, ZIP `README.txt`, script messages) uses full stops, never a mid-text semicolon. Commit messages: title plus one short paragraph, no lists, no trailers (see the project memory notes).
- This shell is not elevated. Nothing here needs elevation.

## Review Focus

Each line is a condition the tests below do not all exercise by themselves. The final reviewer checks each deliberately.

1. A stale, truncated or tampered ZIP or checksum file is caught and fails the script, not shipped (Task 2 negative tests).
2. `SHA256SUMS.txt` works with `sha256sum -c` and with the README's PowerShell instructions: lowercase hex, two spaces, bare file names, LF line endings, no BOM (Task 2).
3. The release job builds the version release-please announced: `tauri.conf.json`'s version at the release SHA must equal the release version output, or the job fails before building (Task 4).
4. The guard fails while any unpublished draft exists and passes otherwise, and `release-please`'s own run is not blocked by the draft it creates later (Tasks 1 and 4).
5. The job that uploads to a draft with no tag uses a method proven by the Task 1 spike, and a failed upload cannot publish anything.
6. The portable ZIP is usable by the first-run flow: `sluiced.exe` sits next to `sluice-app.exe`, the notices and licence are present, and the ZIP's `README.txt` states the WebView2 and "installer or portable, not both" rules (Tasks 2 and 5).
7. CI and release run the same packaging code, in the same order relative to the installer builds, so the ZIP in CI holds the same app build as the setup beside it (Task 3).

---

### Task 1: Spike, uploading to a draft that has no tag

**Files:**
- Modify: `docs/superpowers/specs/2026-12-19-release-pipeline-design.md` (append a "## Spike result" section)

**Interfaces:**
- Produces: the exact `gh` commands that Task 4 uses to (a) detect unpublished drafts and (b) upload files to a draft release by tag name or by id, and what `release-please` outputs mean for them.

- [ ] **Step 1: Create the throwaway draft**

Run: `gh release create spike-draft-delete-me --draft --title "spike (delete me)" --notes "Throwaway draft for the release pipeline spike." --target main`
Expected: prints a draft release URL. `git ls-remote --tags origin spike-draft-delete-me` prints nothing, confirming that a draft creates no tag.

- [ ] **Step 2: Try the upload by tag name**

Make a small file (for example `printf 'spike' > "$TEMP/spike.txt"`), then run `gh release upload spike-draft-delete-me "$TEMP/spike.txt"`.
Expected: either it uploads, or it fails with "release not found". Record which. If it fails, upload with the release id instead: get the id from `gh api repos/nureka-rodrigo/Sluice/releases --jq '.[] | select(.name=="spike (delete me)") | .id'` and run `gh api --method POST -H "Content-Type: application/octet-stream" "https://uploads.github.com/repos/nureka-rodrigo/Sluice/releases/<id>/assets?name=spike.txt" --input "$TEMP/spike.txt"`. Record which method works.

- [ ] **Step 3: Check the guard query**

Run: `gh release list --json isDraft,tagName --jq '[.[] | select(.isDraft)] | length'`
Expected: `1` while the draft exists. If `gh release list` does not show drafts or the field names differ, find the query that does (try `gh api repos/nureka-rodrigo/Sluice/releases --jq '[.[] | select(.draft)] | length'`) and record the working one.

- [ ] **Step 4: Delete the draft and confirm a clean state**

Run: `gh release delete spike-draft-delete-me --yes` (without `--cleanup-tag`), then the guard query again.
Expected: the query prints `0`, and `git ls-remote --tags origin` shows no `spike-draft-delete-me`.

- [ ] **Step 5: Record and commit**

Append "## Spike result" to the design doc: which upload method works on a tag-less draft, the working guard query, and that drafts create no tag. Commit: `git add -- docs/superpowers/specs/2026-12-19-release-pipeline-design.md && git commit -m "docs: what a draft release allows" -- docs/superpowers/specs/2026-12-19-release-pipeline-design.md` with a one-paragraph body.

---

### Task 2: The packaging script

**Files:**
- Create: `scripts/package-release.ps1`

**Interfaces:**
- Consumes: `scripts/build-installer.ps1 [-Version x.y.z]` (prints the setup path as its last line), `target/release/{sluice-app,sluiced,sluice}.exe`, `app/THIRD-PARTY-NOTICES.md`, `LICENSE`, the version in `app/src-tauri/tauri.conf.json`.
- Produces: `scripts/package-release.ps1 [-Version <string>] [-SkipBuild] [-VerifyOnly]`. Writes `target/release/dist/Sluice_<v>_x64-setup.exe`, `target/release/dist/Sluice_<v>_x64-portable.zip`, `target/release/dist/SHA256SUMS.txt`. The last line printed is the dist folder path. Exit code 0 on success, non-zero with a message on any failed check. `-VerifyOnly` runs only the checks against what is already in `dist`. `-SkipBuild` skips `build-installer.ps1` and expects the setup file at `target/release/bundle/nsis/Sluice_<v>_x64-setup.exe` and the three exes already in `target/release`. `-Version` defaults to the `tauri.conf.json` version.

- [ ] **Step 1: Run the not-yet-existing script (RED)**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-release.ps1 -VerifyOnly`
Expected: fails because the file does not exist.

- [ ] **Step 2: Implement `scripts/package-release.ps1` in `scripts/package-release.ps1`**

Follow the style of `build-installer.ps1` (header comment with usage, `$ErrorActionPreference = 'Stop'`, `Set-Location $root`, a `Run` helper). Behaviour:
1. Unless `-SkipBuild` or `-VerifyOnly`, run `scripts/build-installer.ps1` (pass `-Version` only if given) and use the path it prints.
2. Stage files in a temp folder and make the ZIP with `Compress-Archive -Path "<stage>\*"` so entries sit at the ZIP root. Entries: `sluice-app.exe`, `sluiced.exe`, `sluice.exe`, `THIRD-PARTY-NOTICES.md`, `LICENSE`, and a generated `README.txt`. The `README.txt` text (full stops, no mid-text semicolons) says: Sluice portable. Sluice needs the Microsoft Edge WebView2 runtime, which Windows 11 includes. Start `sluice-app.exe`, and when it offers to set up the background service, accept the one administrator prompt. Use either this ZIP or the installer, not both, because both put the service in `C:\Program Files\Sluice`. Source and licence: https://github.com/nureka-rodrigo/Sluice
3. Copy the setup file into `dist`, then write `SHA256SUMS.txt` for the setup file and the ZIP: for each, `<lowercase hex sha256>` + two spaces + the bare file name, one per line, LF endings, UTF-8 without BOM, ending with a final newline.
4. Verify (also the whole of `-VerifyOnly`), failing with a message naming the problem: the ZIP's entry names equal exactly the six expected names (no more, no fewer, no folders), every entry is non-empty, `sluiced.exe` and `sluice-app.exe` start with the `MZ` header, `SHA256SUMS.txt` has exactly two lines naming exactly the setup file and the ZIP, and each hash matches the file now on disk.
5. Print the dist folder path as the last line.

- [ ] **Step 3: Build once and run it end to end (GREEN)**

Run: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-release.ps1` (does the full build, about two minutes).
Expected: exit 0, last line is the dist path, and `target/release/dist` holds the three files.

- [ ] **Step 4: Prove the checksums work with a real tool**

Run in Git Bash: `cd target/release/dist && sha256sum -c SHA256SUMS.txt`
Expected: `OK` for both files. Also run `powershell -NoProfile -Command "(Get-FileHash .\Sluice_*_x64-portable.zip -Algorithm SHA256).Hash.ToLower()"` and confirm it equals the ZIP's line in the file.

- [ ] **Step 5: Negative tests, each must fail**

For each case run `scripts/package-release.ps1 -VerifyOnly` and expect a non-zero exit and a message naming the problem, then restore by re-running with `-SkipBuild`:
1. Append one byte to the ZIP in `dist` (checksum mismatch).
2. Delete `SHA256SUMS.txt`.
3. Build a ZIP in `dist` with an extra file or a missing `sluiced.exe` (use `Compress-Archive`), keeping its line in `SHA256SUMS.txt` correct (entry-set check).
Expected: three failures with three different messages, then a passing `-VerifyOnly` after restoring.

- [ ] **Step 6: Commit**

`git add scripts/package-release.ps1` and commit `feat(release): package the setup file, a portable ZIP and checksums` with a one-paragraph body saying what it builds and verifies.

---

### Task 3: CI runs the packaging

**Files:**
- Modify: `.github/workflows/ci.yml` (the `installer` job)

**Interfaces:**
- Consumes: `scripts/package-release.ps1 -SkipBuild` from Task 2.

- [ ] **Step 1: Add the step**

In the `installer` job, insert a step named `Package the release files` (shell `pwsh`, run `./scripts/package-release.ps1 -SkipBuild`) directly after `Build the installer` and before `Build a newer installer`, so the ZIP holds the same app build as the current-version setup file. Update the job's header comment to mention that it also checks the release packaging.

- [ ] **Step 2: Verify the workflow still parses and the order is right**

Run: `python -c "import yaml,sys; d=yaml.safe_load(open('.github/workflows/ci.yml')); print([s.get('name') or s.get('uses') for s in d['jobs']['installer']['steps']])"`
Expected: `Build the installer`, `Package the release files`, `Build a newer installer`, in that order. (If PyYAML is missing, install it with `python -m pip install --user pyyaml`.)

- [ ] **Step 3: Commit**

Commit `ci: run the release packaging on every pull request` with a one-paragraph body. The first real run of this step is the pull request's own CI.

---

### Task 4: The release workflow and draft releases

**Files:**
- Modify: `release-please-config.json`
- Modify: `.github/workflows/release.yml`

**Interfaces:**
- Consumes: `scripts/package-release.ps1` (Task 2), the draft upload and guard commands proven in Task 1's spike section.
- Produces: the `release-please` job outputs `release_created`, `tag_name`, `version`, and a new `sha` (from the action's `sha` output). A `build-windows` job that attaches `Sluice_<v>_x64-setup.exe`, `Sluice_<v>_x64-portable.zip` and `SHA256SUMS.txt` to the draft release.

- [ ] **Step 1: Confirm the draft option name**

Use Context7 (`/googleapis/release-please-action`, query "draft release config option in release-please-config.json") and confirm the config key and where it goes (package level or top level). Write down what you found in the ledger.

- [ ] **Step 2: Turn on drafts**

Add `"draft": true` to `release-please-config.json` where Step 1 says. Do not add `force-tag-creation`.

- [ ] **Step 3: Rewrite `release.yml`**

Keep: `workflow_dispatch` only, the permissions, the concurrency group, the App token step, the release-please step and the Cargo.lock sync steps. Change:
1. The header comment: the release is a draft, a person publishes it, publishing creates the tag, and an unpublished draft blocks the next run.
2. Add an output `sha: ${{ steps.rp.outputs.sha }}` to the `release-please` job.
3. Add a guard step after the App token step and before release-please, with `GH_TOKEN` set to the App token, using the query that Task 1 proved, failing when the count is greater than zero. Failure message: `An unpublished draft release exists. Publish it or delete it before running Release again (see docs/MAINTAINING.md).`
4. Replace `build-windows` and delete the `checksums` job. `build-windows` runs when `release_created == 'true'` on `windows-latest` with `permissions: contents: write, id-token: write, attestations: write` and a timeout of 45 minutes. Steps: checkout with `ref: ${{ needs.release-please.outputs.sha }}`; the same Rust, cache, pnpm, Node and `pnpm install --frozen-lockfile` steps as the CI `installer` job; a `pwsh` step that fails unless the version in `app/src-tauri/tauri.conf.json` equals `needs.release-please.outputs.version`; run `./scripts/package-release.ps1`; `actions/attest-build-provenance@v4` with `subject-path` listing `target/release/dist/*.exe` and `target/release/dist/*.zip`; then the upload step from Task 1 (`gh release upload` by tag or by id) for the three files in `target/release/dist`, with `GH_TOKEN: ${{ secrets.GITHUB_TOKEN }}`.

- [ ] **Step 4: Verify what can be verified locally**

Run: `python -c "import yaml; d=yaml.safe_load(open('.github/workflows/release.yml')); print(list(d['jobs'])); print(d['jobs']['release-please']['outputs'])"`
Expected: jobs are `release-please` and `build-windows` only, outputs include `sha`. Run `python -c "import json; json.load(open('release-please-config.json')); print('json ok')"`. Check by reading that every `needs.release-please.outputs.*` name used by `build-windows` is declared. Run the version-equality logic once locally in PowerShell against the current `tauri.conf.json` version with a matching and a non-matching value, and confirm it passes then fails.

- [ ] **Step 5: Commit**

Commit `ci: build the release as a draft with the installer, a portable ZIP and checksums` with a one-paragraph body that says the workflow is untested until a real release runs.

---

### Task 5: Documentation

**Files:**
- Modify: `README.md`, `docs/MAINTAINING.md`, `docs/superpowers/specs/2026-12-16-sluice-v1-design.md`

**Interfaces:**
- Consumes: the final asset names and the guard and recovery rules from the design doc.

- [ ] **Step 1: README download section**

Replace the Download table and verify block: files `Sluice_<version>_x64-setup.exe` and `Sluice_<version>_x64-portable.zip`; say these are unsigned, so Windows SmartScreen warns, and what "More info, Run anyway" means; "use the installer or the portable ZIP, not both" with the reason (both use `C:\Program Files\Sluice`); the portable ZIP needs the WebView2 runtime; verify with `Get-FileHash` against `SHA256SUMS.txt` and with `gh attestation verify <file> --repo nureka-rodrigo/Sluice`. Do not mention code signing as done.

- [ ] **Step 2: `docs/MAINTAINING.md` Releasing section**

Remove the "Release pipeline (PR 5, not built yet)" paragraph and describe what exists: the draft, the guard rule, step 5 "run the checklist then publish the draft", a pre-publish checklist (download the real setup file from the draft and install it on a real machine, run an interactive upgrade and an uninstall with the history box unticked and ticked, check that sign-in startup survives an upgrade, compare `SHA256SUMS.txt` with the downloaded files, install the ZIP build on a machine that has no service), and the "If a release run fails" runbook from the design doc. Mention that `v0.1.0` is unsigned and `v1.0.0` follows SignPath approval.

- [ ] **Step 3: v1 design asset table**

In `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` fix the release assets table: real file names (`Sluice_0.1.0_x64-setup.exe`, `Sluice_0.1.0_x64-portable.zip`), drop `.msi`. Update the phase-6 status row: PR 5 built, pending the first real release.

- [ ] **Step 4: Verify no stale text**

Run: `grep -rn "sluice_<version>\|sluice_0\.1\.0\|\.msi\|not built yet\|NSIS and MSI" README.md docs CONTRIBUTING.md` (ignore matches inside `docs/superpowers/plans` and spec history that describe the past).
Expected: no matches in README, MAINTAINING or the v1 design table.

- [ ] **Step 5: Commit**

Commit `docs: how to download, verify and release Sluice` with a one-paragraph body.

---

### Task 6: Gate

**Files:** none

- [ ] **Step 1: Run the full local gate**

Run: `cargo fmt --all --check; cargo clippy --workspace --all-targets --locked -- -D warnings; cargo test --workspace --locked; pnpm --dir app test; pnpm --dir app build` and re-run `scripts/package-release.ps1 -VerifyOnly`.
Expected: all pass (no Rust or front-end code changed, so the counts are unchanged: 360 Rust, 210 front-end).

- [ ] **Step 2: Confirm the branch contains no workflow trigger change and no tag-creating option**

Run: `grep -n "push:\|force-tag-creation" .github/workflows/release.yml release-please-config.json`
Expected: no matches.
