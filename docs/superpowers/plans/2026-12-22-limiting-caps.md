# Upload Caps (Limiting PR 2) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The user can cap how fast one app uploads, see every cap, and remove it.

**Architecture:** A cap is a Windows QoS policy on the program's full path, made by the service through WMI and named after the service's rule group, next to the firewall rules of a block. The list already has a place for the cap (`limits.up_bps`). The protocol changes from "set this whole rule" to "change the block" and "change the cap", so one never wipes the other.

**Tech Stack:** Rust (`windows` 0.62: WMI, COM), SQLite, Tauri 2, SolidJS, PowerShell (CI installer check).

**Spec:** `docs/superpowers/specs/2026-12-22-limiting-design.md`

## Global Constraints

- No kernel driver. Rules match the program path only, never a remote address.
- Upload only. Lowest cap 64 Kbps = `8_000` bytes/s. Highest `1_250_000_000` bytes/s (10 Gbps, a builder's call).
- `up_bps` is **bytes** per second everywhere. Windows takes bits: multiply by 8 only in `qos.rs`.
- Never limitable: System, Unknown, `svchost.exe`, Sluice's own programs. The service refuses them.
- With the prompt on (default), every change needs admin. The service checks the caller.
- A chip never looks capped while the cap is not in effect. An app without a limit gets no added delay.
- Never touch a QoS policy or firewall rule that Sluice did not make.
- Service under 30 MB and 1% CPU. UI text has no semicolons and uses ordinary words.
- Branch `feat/upload-caps`, PR into `main`. Conventional Commit titles, one short paragraph at most, no co-author or "Generated with" lines.
- Check Context7 or the crate source before using a Windows API not shown here.

## Review Focus

1. Changing one kind of limit keeps the other: block, cap, then unblock leaves the cap (Task 3).
2. A cap of 0, 7 999 or `u64::MAX` from any client is refused before Windows is touched (Tasks 3, 4, 5).
3. Removing one group's caps leaves other groups' and other software's policies alone (Task 2).
4. A cap that Windows lost, or holds at another rate, shows as not in effect and is put back at start (Task 3).
5. The cap dialog changes the app it was opened for, even when the list re-sorts behind it (Task 7).

---

### Task 1: The limiter reports each kind of limit

A refactor. Behaviour does not change, so the existing tests are the gate.

**Files:**
- Modify: `crates/sluice-core/src/traits.rs`, `crates/sluice-core/src/lib.rs`, `crates/sluice-limit-win/src/firewall.rs`, `crates/sluice-limit-linux/src/lib.rs`, `crates/sluice-daemon/src/limits.rs`, `crates/sluice-daemon/src/testutil.rs`

**Interfaces:**
- Produces, exported from `sluice_core`:

```rust
/// What one app has in the OS now.
pub struct Applied { pub app: AppId, pub blocked: bool, pub up_bps: Option<u64> }
/// Why limits of each kind would have no effect on this PC now.
pub struct Problems { pub block: Option<String>, pub cap: Option<String> }

pub trait Limiter: Send {
    fn capabilities(&self) -> LimiterCaps;
    /// Make the OS match `rule`: its block and its cap, or neither.
    fn apply(&mut self, rule: &LimitRule) -> Result<()>;
    fn remove(&mut self, app: &AppId) -> Result<()>;
    fn applied(&mut self) -> Result<Vec<Applied>>;
    fn owned(&mut self) -> Result<Vec<AppId>>;
    fn problems(&mut self) -> Problems;
}
```

- `Fake` in testutil: `State { applied: BTreeMap<AppId, Applied>, problems: Problems, fail: bool, partial: BTreeSet<AppId> }`.

- [ ] **Step 1:** Change the trait and every implementer. `applied()` returns `blocked: true, up_bps: None` for the firewall's complete blocks. `problem()` becomes `problems().block`.
- [ ] **Step 2:** Run `cargo test` and `cargo clippy --workspace --all-targets -- -D warnings`. Expected: all pass, no test removed.
- [ ] **Step 3:** Commit `refactor: report each kind of limit from the limiter`.

---

### Task 2: Caps in Windows

**Files:**
- Create: `crates/sluice-limit-win/src/com.rs` (the `Com` guard, moved), `crates/sluice-limit-win/src/qos.rs`, `crates/sluice-limit-win/src/limiter.rs`
- Modify: `crates/sluice-limit-win/src/firewall.rs`, `lib.rs`, `Cargo.toml` (add `Win32_System_Wmi`, `Win32_System_Rpc`)

**Interfaces:**
- Consumes: `Applied`, `Problems`, `Limiter` (Task 1).
- Produces: `WindowsLimiter::{new, with_group, remove_all}` as before, now covering caps. Inside the crate: `Firewall` (the current firewall code, no `Limiter` impl) and `Qos { group: String }` with `set(&self, app, up_bps: u64)`, `remove(&self, app)`, `caps(&self) -> Result<Vec<(AppId, u64)>>`, `remove_all(&self) -> Result<usize>`, `problem(&self) -> Option<String>`.

**Decisions:**
- WMI namespace `ROOT\StandardCimv2`, class `MSFT_NetQosPolicySettingData`. Every call passes an `IWbemContext` with `PolicyStore` = `localhost`. Call `CoSetProxyBlanket` on the services proxy.
- Policy `Name` = `"{group} cap {h:016x}"`, `h` = FNV-1a 64 of the path (no backslash in a name, and stable across builds). Ours = names that start with `"{group} cap "`.
- Properties: `Name`, `AppPathNameMatchCondition` = the path, `ThrottleRateAction` = bits/s, `Precedence` = 255 so another program's policy of equal reach does not win. **WMI takes a uint64 as a string (`VT_BSTR`)**, a uint32 as `VT_I4`.
- `set` removes our policy for the path, then creates it. `caps()` returns bytes/s = bits / 8, paths through `lower_path`.
- `problem()`: a connected adapter with `ms_pacer` off (`MSFT_NetAdapterBindingSettingData` against `MSFT_NetAdapter` operational status up) gives `"QoS Packet Scheduler is off on your network adapter, so upload caps do not work."`. Unreadable gives `"Sluice cannot read upload caps, so they may not work."`.
- `WindowsLimiter::apply` sets or clears each kind to match the rule, and on a failed add leaves no half of that change behind. `owned()` is the union of both. `capabilities().upload` is true.

- [ ] **Step 1: Write the failing tests** (unit tests in `qos.rs` and `limiter.rs`, test groups `SluiceTest-<label>-<pid>`, elevated ones skip like the firewall tests):

```rust
#[test] fn policy_names_are_stable_and_belong_to_one_group() {
    let a = policy_name("Sluice", &app());
    assert_eq!(a, policy_name("Sluice", &app()));
    assert!(a.starts_with("Sluice cap ") && !a.contains('\\'));
    assert!(!policy_name("Sluice (dev)", &app()).starts_with("Sluice cap "));
}
#[test] fn a_connected_adapter_without_the_scheduler_is_a_problem() {
    let off = [("Wi-Fi", false), ("Ethernet", true)];
    assert!(scheduler_off(&off, &["Wi-Fi"]));
    assert!(!scheduler_off(&off, &["Ethernet"]));
    assert!(!scheduler_off(&off, &[]));
}
#[test] fn reading_caps_needs_no_admin()           // caps() of an unused group is empty, problem() returns
#[test] fn a_cap_appears_changes_and_goes_away()   // elevated: set 8_000 → [(app, 8_000)]; set 125_001 → [(app, 125_001)], one policy; remove → []
#[test] fn one_group_never_removes_the_caps_of_another()  // elevated: as the firewall test
#[test] fn a_rule_sets_both_kinds_and_clearing_one_keeps_the_other()  // elevated, limiter.rs: apply{blocked, Some(125_000)} → Applied{true, Some(125_000)}; apply{false, Some(125_000)} → {false, Some}; remove → owned() empty
```

- [ ] **Step 2:** Run `cargo test -p sluice-limit-win`. Expected: FAIL to compile (`policy_name`, `scheduler_off`, `Qos` not found).
- [ ] **Step 3:** Implement. Delete `caps_are_refused_for_now`. Keep `a_block_appears_is_listed_and_goes_away` working through `WindowsLimiter`.
- [ ] **Step 4:** Run `cargo test -p sluice-limit-win -- --nocapture`. Expected: PASS, elevated tests print `skipped:` locally. They run on CI. Ask the user before an elevated local run.
- [ ] **Step 5:** Commit `feat: cap uploads with a Windows QoS policy`.

---

### Task 3: The service keeps caps, protocol 8

**Files:**
- Modify: `crates/sluice-core/src/limit.rs`, `crates/sluice-ipc/src/lib.rs`, `crates/sluice-daemon/src/limits.rs`, `crates/sluice-daemon/src/server.rs`, `app/src-tauri/src/limits.rs` and `crates/sluice-daemon/src/service.rs` (only so the block commands compile)

**Interfaces:**
- Produces:

```rust
// sluice_core
pub const MIN_CAP_BPS: u64 = 8_000;
pub const MAX_CAP_BPS: u64 = 1_250_000_000;
// sluice_ipc, PROTOCOL_VERSION = 8. `SetLimit` is removed, `RemoveLimit` stays.
Request::SetBlocked { app: AppId, blocked: bool }
Request::SetCap { app: AppId, up_bps: Option<u64> }
pub struct LimitStatus { app, name, blocked, up_bps, active /* block */, cap_active: bool }
pub struct LimitsReply { rules, prompt, problem /* blocks */, cap_problem: Option<String> }
// daemon
Limits::set_blocked(&self, app: &AppId, blocked: bool) -> Result<(), String>
Limits::set_cap(&self, app: &AppId, up_bps: Option<u64>) -> Result<(), String>
Limits::remove(&self, app: &AppId)   // lifts both, unchanged
```

**Decisions:**
- A change reads the stored row under the lock, merges, applies, saves. It covers every row with the app's `version_key`. A row left with neither kind is removed.
- Cap outside `MIN_CAP_BPS..=MAX_CAP_BPS`: refused with `"That cap is out of range."`. Delete `NO_CAPS`.
- `reconcile` applies a row when `applied()` differs from it in either kind.
- `cap_active` = the row has a cap, `problems().cap` is `None`, and Windows holds exactly that rate.

- [ ] **Step 1: Write the failing tests** in `limits.rs`:

```rust
fn a_cap_and_a_block_do_not_wipe_each_other()
    // set_blocked(true); set_cap(Some(125_000)) → row (blocked, Some(125_000)); set_blocked(false) → (false, Some(125_000)), Fake applied cap still 125_000; set_cap(None) → no row, nothing applied
fn a_cap_out_of_range_never_reaches_the_os()
    // for bad in [0, 7_999, MAX_CAP_BPS + 1, u64::MAX]: Err("That cap is out of range."), Fake applied empty, no row. 8_000 and MAX_CAP_BPS are Ok
fn a_lost_or_changed_cap_is_not_in_effect_and_is_restored()
    // cap 125_000; Fake holds Some(8_000) → reply cap_active false; reconcile() → Fake holds Some(125_000), cap_active true
fn a_cap_problem_does_not_turn_blocks_off()
    // Fake problems.cap = Some("x"): blocked+capped row → active true, cap_active false, reply.cap_problem Some("x")
fn a_new_version_gets_the_same_cap()
    // cap on OLD, follow(NEW) → row and Fake cap for NEW
fn lifting_a_cap_covers_every_version()
    // rows OLD and NEW capped; set_cap(NEW, None) → both gone
```

And in `server.rs`: a non-admin `SetCap` gets `NEEDS_ADMIN` with the prompt on, and `Ok` with it off (follow the existing `SetLimit` tests, renamed to `SetBlocked`).

- [ ] **Step 2:** Run `cargo test -p sluice-daemon limits`. Expected: FAIL to compile (`set_cap` not found).
- [ ] **Step 3:** Implement, updating the two callers so the workspace builds.
- [ ] **Step 4:** Run `cargo test` and clippy. Expected: PASS.
- [ ] **Step 5:** Commit `feat: keep upload caps in the service`.

---

### Task 4: Commands, uninstall and the CI installer check

**Files:**
- Modify: `crates/sluice-daemon/src/cli.rs`, `service.rs`, `scripts/installer-check.ps1`

**Interfaces:**
- Consumes: Task 3 requests and `MIN_CAP_BPS`/`MAX_CAP_BPS`.
- Produces: `sluiced limit cap <path> <bytes-per-second>` and `sluiced limit uncap <path>`. `LimitCommand::{Block, Unblock, Cap(String, u64), Uncap, Prompt}`. `Unblock` sends `SetBlocked{false}`, so a cap stays.

- [ ] **Step 1: Write the failing tests:** `limit_forms` accepts `["limit","cap",p,"125000"]` and `["limit","uncap",p]`, and rejects `cap` with no number, `"-1"`, `"1e6"`, `"7999"`, and `"1250000001"` with the usage exit code. `a_limit_command_names_the_app_as_the_service_knows_it` also expects `SetCap { up_bps: Some(125_000) }` and `SetCap { up_bps: None }` with normalised paths, and `Unblock` → `SetBlocked { blocked: false }`.
- [ ] **Step 2:** Run `cargo test -p sluice-daemon cli service`. Expected: FAIL.
- [ ] **Step 3:** Implement. Uninstall already calls `remove_all`, which now covers caps. Change its message to `"Removed Sluice's firewall rules and upload caps."`.
- [ ] **Step 4:** In `installer-check.ps1`, next to the block checks, add `Measure-Upload` (1 MB of zero bytes to `https://speed.cloudflare.com/__up` with `curl.exe`, returns `time_total` seconds) and checks: before any cap it is under 5 s; after `limit cap <curl> 125000` it is 5 s or more (about 8 s at 1 Mbps, which also proves a lower-case path matches); the cap is still there after the upgrade; `limit uncap` brings it under 5 s; after uninstall `Get-NetQosPolicy` lists no `Sluice cap *`; after reinstall the cap is back.
- [ ] **Step 5:** Run `cargo test`, and parse the script: `pwsh -NoProfile -Command "$e=$null; [void][System.Management.Automation.Language.Parser]::ParseFile((Resolve-Path scripts/installer-check.ps1),[ref]$null,[ref]$e); $e.Count"`. Expected: PASS and `0`. The script first runs on CI.
- [ ] **Step 6:** Commit `feat: cap and uncap from the command line`.

---

### Task 5: App commands

**Files:**
- Modify: `app/src-tauri/src/limits.rs`

**Interfaces:**
- Produces: `Change::{Block, Unblock, Cap { app, up_bps: u64 }, Uncap { app }, Prompt}`, serialised as `{"kind":"cap","app":…,"up_bps":…}`.

- [ ] **Step 1: Write the failing tests:** `arguments(Cap{app, 125_000})` is `limit cap "c:\a b.exe" 125000`; `None` for each bad path already listed in the block test and for `7_999` and `1_250_000_001`; `Uncap` gives `limit uncap "…"`; `unelevated_request` maps the four app changes to `SetBlocked` and `SetCap`.
- [ ] **Step 2:** Run `cargo test -p sluice-app limits`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run it again, then clippy. Expected: PASS.
- [ ] **Step 5:** Commit `feat: change caps from the app`.

---

### Task 6: What the screens say

**Files:**
- Modify: `app/src/limits.ts`, `limits.test.ts`, `types.ts`, `limitsStore.ts`, `settings.ts`, `settings.test.ts`

**Interfaces:**
- Produces in `limits.ts` (all pure, `unit: RateUnit` from `format.ts`):

```ts
export const CAP_PRESETS = [32_000, 125_000, 250_000, 625_000, 1_250_000]; // bytes/s
export function capLabel(bps: number | null, unit: RateUnit): string;      // "No cap", "↑ 2 Mbps"
export function capFromField(text: string, unit: RateUnit): number | null; // field is Mbps or MB/s
export function capToField(bps: number, unit: RateUnit): string;
export function capFromSlider(pos: number): number;                        // 0..1000, log, 8_000..125_000_000
export function sliderFromCap(bps: number): number;
export function limitsNote(reply: LimitsReply | null): string | null;      // replaces blockedNote
export function capDidNothing(reply: LimitsReply | null, app: string): string | null;
```

- `LimitStatus` gains `cap_active`, `LimitsReply` gains `cap_problem`, `LimitChange` gains the two kinds.

- [ ] **Step 1: Write the failing tests:**

```ts
capLabel(null,"bits") === "No cap"; capLabel(250_000,"bits") === "↑ 2 Mbps"; capLabel(8_000,"bits") === "↑ 64 Kbps"; capLabel(312_500,"bits") === "↑ 2.5 Mbps"; capLabel(250_000,"bytes") === "↑ 250 KB/s"
capFromField("2","bits") === 250_000; capFromField("0.064","bits") === 8_000; capFromField("0.25","bytes") === 250_000
for bad of ["", "abc", "0", "-1", "0.01", "1e9"]: capFromField(bad,"bits") === null
capToField(250_000,"bits") === "2"; capToField(8_000,"bits") === "0.064"
capFromSlider(0) === 8_000; capFromSlider(1000) === 125_000_000; sliderFromCap(capFromSlider(500)) === 500
limitsNote: two blocks in effect and one cap → "2 blocked · 1 capped"; a cap not in effect → "1 not in effect"; blocked and capped app counts once in each; nothing → null
capDidNothing: in effect → null; not in effect → reply.cap_problem ?? "Cap is not in effect."
changeFailed for a cap: "Cap was cancelled.", "Could not cap a (code 1).", and for uncap "Could not remove the cap on a (code 1)."
STOPPED_NOTE === "Blocked and capped apps stay limited while the service is stopped."
promptHelper(true) === "Windows asks before any block or cap is added or removed."; promptHelper(false) === "Any program you run can change blocks and caps."
uninstallText(true) ends with "Blocks and caps are lifted."
```

`changeFailed(name, change: "block" | "unblock" | "cap" | "uncap", result)` replaces its boolean.

- [ ] **Step 2:** Run `pnpm --filter sluice-app test`. Expected: FAIL.
- [ ] **Step 3:** Implement, and have `limitsStore.changeLimit` show `capDidNothing` after a done cap, as it does for a block.
- [ ] **Step 4:** Run the tests again. Expected: PASS.
- [ ] **Step 5:** Commit `feat: word upload caps in the front end`.

---

### Task 7: The chip and the dialog

**Files:**
- Create: `app/src/CapChip.tsx`, `app/src/CapDialog.tsx`, `app/src/capTarget.ts`
- Modify: `app/src/App.tsx`, `views/Live.tsx`, `views/Apps.tsx`, `views/Settings.tsx` (Limits card description: `"Who may block or cap an app, or lift a limit."`), `styles.css`

**Interfaces:**
- Consumes: Task 6.
- Produces: `capTarget.ts`: `capTarget(): { app: string; name: string } | null`, `openCap(app, name)`, `closeCap()`.

**Decisions:**
- Chip: a button showing `capLabel`, only for `limitable` apps, disabled when not connected or a change is pending. A stored cap not in effect shows in the error colour; on Apps also "Cap is not in effect" with "Remove", like the block switch.
- One native `<dialog>` in `App.tsx`, reading only `capTarget()`, so a re-sorted list cannot change which app it edits. Title "Upload cap for {name}". Preset buttons, a range slider, a number field labelled with the unit, then "Set cap", "Remove cap" (only when capped) and "Cancel". Nothing is sent while the slider moves. "Set cap" is disabled while the field is not a valid cap.
- Top apps gets an "Upload cap" column before Block. Apps gets one before Block. The header note is `limitsNote`.

- [ ] **Step 1: Write the failing check:** a throwaway `app/_preview.html` and `app/src/_preview.tsx` (as used for the Settings cards) that set `setLimits` with one capped app, run vite on port 1430, and dump the DOM with headless Edge. Assert: the Live screen has a chip `↑ 2 Mbps` and `No cap` chips; after clicking a chip the dialog title names that app and still does 3 s later with demo data re-sorting; no chip on a `svchost.exe` row.
- [ ] **Step 2:** Run it. Expected: no chip found.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the check, then screenshot Live, Apps and the open dialog at 1440 and 900 wide, dark and light. Expected: no clipped names or wrapped chips. Delete the preview files and stop the vite process you started.
- [ ] **Step 5:** Run `pnpm --filter sluice-app test` and `pnpm app:build`. Expected: PASS. `settingsLook.test.ts` pins layout rules, so read any failure there.
- [ ] **Step 6:** Commit `feat: add the upload cap chip`.

---

### Task 8: Docs, hand checks and the PR

**Files:**
- Modify: `README.md` (a "Cap uploads" feature line, and `crates/sluice-limit-win   blocking with Windows Firewall, upload caps with Windows QoS`), `docs/superpowers/specs/2026-12-22-limiting-design.md` section 8, the v1 design roadmap row

- [ ] **Step 1:** Update the docs. Commit `docs: describe upload caps`.
- [ ] **Step 2:** Hand checks, with the user (each change shows an admin prompt):
  - Cap Chrome or Steam at 1 and 5 Mbps and measure an upload. This PC has other software's priority policies for both, the case the test could not settle. If the cap does not hold, stop and report.
  - `iperf3` at several rates if it is installed (ask before downloading it), else the `curl` upload.
  - A cap survives a restart of Windows.
  - Turn QoS Packet Scheduler off on the adapter: the chip must show not in effect. Turn it back on.
  - Left from PR 1: Windows Firewall off and on, one Store app (block and cap).
  - Service memory and CPU with 20 limited apps and the app open: under 30 MB and 1%.
- [ ] **Step 3:** Record the results in spec section 8 and commit.
- [ ] **Step 4:** Ask before pushing. Open `feat: cap how fast an app uploads` into `main`, saying what was and was not checked.
