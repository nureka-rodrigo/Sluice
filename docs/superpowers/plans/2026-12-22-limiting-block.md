# Block (Limiting PR 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A per-app switch that cuts a program off from the network, with admin approval by default.

**Architecture:** The service is the only writer of rules. It keeps the list in the history database and mirrors it into Windows Firewall. A change reaches it over the pipe, where it checks that the caller is an elevated administrator unless the user switched the prompt off. With the prompt on, the app runs `sluiced limit ...` elevated.

**Tech Stack:** Rust, the `windows` crate 0.62 (Windows Firewall COM API), SQLite, Tauri 2, SolidJS.

**Spec:** `docs/superpowers/specs/2026-12-22-limiting-design.md`. Upload caps are PR 2 and not in this plan.

## Global Constraints

- No kernel driver. Rules match the program path only, never a remote address.
- Service budget stays under 30 MB and 1% CPU.
- Never limitable: System, Unknown, `svchost.exe` and Sluice's own programs. The service refuses them, not only the UI.
- By default every change needs admin. Changing the prompt setting always needs admin.
- A switch never looks on when the block is not in effect.
- A block cuts the program's own traffic. UI text never promises a total cut-off.
- UI text has no semicolons and uses ordinary words.
- Branch `feat/limiting`, PR into `main`. Conventional Commit titles, one short paragraph at most, no co-author or "Generated with" lines.
- Before using a crate or Tauri API not shown here, check current docs with Context7.

## Review Focus

1. Unblocking an app after it updated (two version folders listed) must leave it unblocked, not re-add the block (Task 6).
2. A test or developer service with `SLUICE_DATA_DIR` must never remove the real service's rules (Task 6).
3. A database that cannot be read must leave Windows rules alone and disable the switches (Tasks 6, 7).
4. A path holding `"`, a control character or a trailing backslash must be refused before anything runs elevated (Tasks 1, 9).
5. With Windows Firewall off, a blocked app's switch must not look on (Tasks 6, 10).

---

### Task 1: Which apps can be limited, and version folders

**Files:**
- Create: `crates/sluice-core/src/limit.rs` (tests inside)
- Modify: `crates/sluice-core/src/lib.rs`, `crates/sluice-core/src/traits.rs`, `crates/sluice-limit-linux/src/lib.rs`, `crates/sluice-limit-win/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub fn limitable(app: &AppId) -> bool`
  - `pub fn version_key(app: &AppId) -> String`: the path with version numbers in folder names replaced by `*`
  - `Limiter` gains `fn applied(&mut self) -> Result<Vec<AppId>>` (apps whose Sluice rules are complete in the OS now) and `fn problem(&mut self) -> Option<String>` (why rules would have no effect now, as text for the user)

- [ ] **Step 1: Write the failing tests**

```rust
fn id(s: &str) -> AppId { AppId(s.to_owned()) }

#[test]
fn only_an_ordinary_program_path_is_limitable() {
    for ok in [r"c:\program files\steam\steam.exe", r"d:\games\x.exe"] {
        assert!(limitable(&id(ok)), "{ok}");
    }
    let long = format!(r"c:\{}.exe", "a".repeat(1024));
    for no in [
        "system", "unknown", "registry", r"\\server\share\x.exe", r"c:\dir\",
        "c:\\a\"b.exe", "c:\\a\nb.exe", long.as_str(),
        r"c:\windows\system32\svchost.exe",
        r"c:\program files\sluice\sluiced.exe",
        r"d:\portable\sluice-app.exe",
        r"c:\program files\sluice\sluice.exe",
    ] {
        assert!(!limitable(&id(no)), "{no:?}");
    }
}

#[test]
fn a_new_version_folder_is_the_same_app() {
    for (a, b) in [
        (r"c:\u\discord\app-1.0.9\discord.exe", r"c:\u\discord\app-1.0.10\discord.exe"),
        (r"c:\p\chrome\131.0.6778.86\a.exe", r"c:\p\chrome\132.0.1\a.exe"),
        (r"c:\p\tool\v1.2.3\a.exe", r"c:\p\tool\v1.3\a.exe"),
        (r"c:\program files\windowsapps\v.app_1.2.3.0_x64__abc\a.exe",
         r"c:\program files\windowsapps\v.app_1.3.0.0_x64__abc\a.exe"),
    ] {
        assert_eq!(version_key(&id(a)), version_key(&id(b)), "{a}");
    }
}

#[test]
fn different_apps_stay_apart() {
    for (a, b) in [
        (r"c:\x\app-1.2\a.exe", r"c:\y\app-1.2\a.exe"),
        (r"c:\x\tool-1.2.exe", r"c:\x\tool-1.3.exe"), // a file name is never changed
        (r"c:\games\half-life 2\hl2.exe", r"c:\games\half-life 3\hl2.exe"),
    ] {
        assert_ne!(version_key(&id(a)), version_key(&id(b)), "{a}");
    }
}
```

- [ ] **Step 2: Run `cargo test -p sluice-core limit`**, expect a compile failure.
- [ ] **Step 3: Implement.** `limitable`: starts with a drive letter and `:\`, at most 1024 characters, no `"` or control character, no trailing `\`, file name not `svchost.exe`, `sluiced.exe`, `sluice-app.exe` or `sluice.exe`. `version_key`: a folder that is a dotted number (`\d+(\.\d+)+`), alone or after a prefix ending in `-`, `_` or `v`, has the number replaced. A `_<dotted number>_` inside a folder name is replaced too. Add the two trait methods, implemented in both stubs as `Ok(vec![])` and `None`.
- [ ] **Step 4: Run `cargo test -p sluice-core`**, expect PASS.
- [ ] **Step 5: Commit** `feat: decide which apps can be limited`

---

### Task 2: Stored limits

**Files:**
- Modify: `crates/sluice-store/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct StoredLimit { pub app: String, pub name: String, pub blocked: bool, pub up_bps: Option<u64> }`
  - `Store::limits() -> Result<Vec<StoredLimit>>` (ordered by `app`), `put_limit(&StoredLimit)` (insert or replace), `delete_limit(app: &str)`
  - `Store::limit_prompt() -> Result<bool>` (default `true`), `set_limit_prompt(on: bool)`
  - `Store::app_name(path: &str) -> Result<Option<String>>`
  - `SCHEMA_VERSION = 5`, tables `limits` and `settings`, with no foreign key to `apps`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn limits_round_trip_and_survive_pruning() {
    let s = Store::open_in_memory().unwrap();
    let rule = StoredLimit { app: r"c:\a.exe".into(), name: "A".into(), blocked: true, up_bps: None };
    s.put_limit(&rule).unwrap();
    s.put_limit(&rule).unwrap(); // replaces, no duplicate
    s.prune(4_000_000_000, 0).unwrap();
    assert_eq!(s.limits().unwrap(), vec![rule.clone()]);
    s.delete_limit(&rule.app).unwrap();
    assert!(s.limits().unwrap().is_empty());
}

#[test]
fn the_prompt_is_on_until_switched_off() {
    let s = Store::open_in_memory().unwrap();
    assert!(s.limit_prompt().unwrap());
    s.set_limit_prompt(false).unwrap();
    assert!(!s.limit_prompt().unwrap());
}
```

Also extend the existing schema test so a database at `user_version=4` opens and accepts `put_limit`.

- [ ] **Step 2: Run `cargo test -p sluice-store`**, expect FAIL.
- [ ] **Step 3: Implement** in the existing `SCHEMA` string and `impl Store`.
- [ ] **Step 4: Run `cargo test -p sluice-store`**, expect PASS.
- [ ] **Step 5: Commit** `feat: store per-app limits`

---

### Task 3: Block with Windows Firewall

**Files:**
- Create: `crates/sluice-limit-win/src/firewall.rs`
- Modify: `crates/sluice-limit-win/src/lib.rs`, `crates/sluice-limit-win/Cargo.toml`, root `Cargo.toml` (`windows = "0.62"` in workspace dependencies)

**Interfaces:**
- Consumes: the `Limiter` trait
- Produces:
  - `pub struct WindowsLimiter` (replaces `QosLimiter`): `new()` uses group `"Sluice"`, `with_group(group: &str)` is for tests
  - `pub fn remove_all(&mut self) -> Result<usize>`: deletes every rule in the group
  - Rules per app: inbound and outbound block, all profiles, enabled, named `"<group> block out: <path>"` and `"<group> block in: <path>"`
  - `apply` with `blocked == false` and no caps removes. `apply` with a cap returns `Error::Unsupported("upload caps are not supported yet")`
  - `capabilities()`: `block: true`, `upload: false`, `download: false`
  - `problem()`: `"Windows Firewall is off, so blocks do not work."` when off for an active profile, or `"A policy or another product controls Windows Firewall, so blocks do not work."` when local rule changes have no effect

- [ ] **Step 1: Write the failing test** (elevated only, skip otherwise, as `elevated_or_skip` in `crates/sluice-daemon/src/testutil.rs` does; add `sluice-ipc` as a dev-dependency for `transport::is_elevated`)

```rust
#[test]
fn a_block_appears_is_listed_and_goes_away() {
    if !elevated_or_skip() { return; }
    let mut limiter = WindowsLimiter::with_group(&format!("SluiceTest-{}", std::process::id()));
    let app = AppId(r"c:\sluice-test\no such program.exe".into());
    let rule = LimitRule { app: app.clone(), up_bps: None, down_bps: None, blocked: true };
    limiter.apply(&rule).unwrap();
    limiter.apply(&rule).unwrap(); // no duplicates
    assert_eq!(limiter.applied().unwrap(), vec![app.clone()]);
    assert_eq!(limiter.remove_all().unwrap(), 2);
    assert!(limiter.applied().unwrap().is_empty());
    limiter.remove(&app).unwrap(); // removing a missing rule is fine
}
```

- [ ] **Step 2: Run `cargo test -p sluice-limit-win`** and see it fail to compile.
- [ ] **Step 3: Implement** with `INetFwPolicy2`, `INetFwRules` and `INetFwRule` from `Win32_NetworkManagement_WindowsFirewall`. Initialise COM (multithreaded) inside each call and hold no COM pointer between calls, so the struct stays `Send`. `applied` lists an app only when both of its rules are enabled block rules, and returns lower-case paths.
- [ ] **Step 4: Run `cargo test -p sluice-limit-win`** and `cargo clippy --workspace --all-targets -- -D warnings`, expect PASS. Locally the test prints that it was skipped. It runs for real in the CI Windows job.
- [ ] **Step 5: Commit** `feat: block apps with Windows Firewall`

---

### Task 4: Protocol 7

**Files:**
- Modify: `crates/sluice-ipc/src/lib.rs`, `crates/sluice-ipc/src/client.rs`, `crates/sluice-daemon/src/server.rs` (only `request_name`, and answer the new requests with `NOT_SUPPORTED` for now)

**Interfaces:**
- Produces:
  - `PROTOCOL_VERSION = 7`
  - `struct LimitStatus { app: String, name: String, blocked: bool, up_bps: Option<u64>, active: bool }`
  - `struct LimitsReply { rules: Vec<LimitStatus>, prompt: bool, problem: Option<String> }`
  - `Request::Limits`, `Request::SetLimitPrompt { on: bool }`, `Response::Limits { reply: LimitsReply }`. `SetLimit` and `RemoveLimit` answer `Ok` or `Error`
  - `client::query_limits() -> Result<LimitsReply, ClientError>`, `client::change_limits(request: &Request) -> Result<(), ClientError>`, plus `query_limits_over(stream)` and `change_limits_over(stream, request)` for tests

- [ ] **Step 1: Write the failing tests.** Round trip each new request and response beside the existing `SetLimit` test in `lib.rs`. In `client.rs`, over a duplex stream: `change_limits_over` gives `Ok(())` for `Response::Ok` and `Err(ClientError::Rejected(m))` for `Response::Error { message: m }`.
- [ ] **Step 2: Run `cargo test -p sluice-ipc`**, expect FAIL.
- [ ] **Step 3: Implement**, following `query_recent` for the client functions.
- [ ] **Step 4: Run `cargo test`**, expect PASS (fix any test that pins protocol 6).
- [ ] **Step 5: Commit** `feat: add limit requests to protocol 7`

---

### Task 5: Who is asking

**Files:**
- Modify: `crates/sluice-ipc/src/transport.rs`, `crates/sluice-ipc/Cargo.toml` (any missing `windows-sys` features)

**Interfaces:**
- Produces: `pub trait Caller { fn is_admin(&self) -> bool; }`, implemented for the Windows `Connection`, for `UnixStream` (`false`) and for `tokio::io::DuplexStream` (`false`)

- [ ] **Step 1: Write the failing test** next to the existing pipe tests, with the same unique-endpoint helper

```rust
#[tokio::test]
async fn the_caller_is_an_admin_only_when_elevated() {
    let endpoint = test_endpoint("caller");
    let listener = Listener::bind_at(&endpoint).unwrap();
    let (server, client) = tokio::join!(listener.accept(), connect_at(&endpoint));
    let (mut server, mut client) = (server.unwrap(), client.unwrap());
    client.write_all(b"x").await.unwrap();
    server.read_exact(&mut [0u8; 1]).await.unwrap();
    assert_eq!(server.is_admin(), is_elevated().unwrap());
    assert_eq!(server.is_admin(), is_elevated().unwrap()); // the thread was reverted
}
```

- [ ] **Step 2: Run `cargo test -p sluice-ipc caller`**, expect FAIL.
- [ ] **Step 3: Implement** with `ImpersonateNamedPipeClient`, then `CheckTokenMembership` for the built-in Administrators SID, then `RevertToSelf`, with no `await` in between. Any error answers `false`. If `RevertToSelf` fails, `std::process::abort()`. A deny-only group on a normal token must answer `false`.
- [ ] **Step 4: Run `cargo test -p sluice-ipc`**, expect PASS. CI runs it elevated.
- [ ] **Step 5: Commit** `feat: let the service check who is asking`

---

### Task 6: Limit rules in the service

**Files:**
- Create: `crates/sluice-daemon/src/limits.rs` (tests inside, with a fake `Limiter`)
- Modify: `crates/sluice-daemon/src/history.rs` (`pub(crate) fn with_store<T>(&self, f: impl FnOnce(&Store) -> T) -> T`), `crates/sluice-daemon/src/main.rs` (`mod limits;`)

**Interfaces:**
- Consumes: Tasks 1, 2, 4 and the `Limiter` trait
- Produces:
  - `#[derive(Clone)] pub struct Limits`, `Limits::new(history: History, limiter: Box<dyn Limiter>, owns_rules: bool) -> Self`
  - `reconcile(&self)`, `set(&self, rule: LimitRule) -> Result<(), String>`, `remove(&self, app: &AppId) -> Result<(), String>`
  - `prompt(&self) -> bool` (`true` when it cannot be read), `set_prompt(&self, on: bool) -> Result<(), String>`
  - `reply(&self) -> Result<LimitsReply, String>`
  - `claim_follow(&self, app: &AppId) -> bool` (no I/O, `true` once for a new path of a limited app), `follow(&self, app: &AppId, name: &str, exists: impl Fn(&AppId) -> bool)`
  - `pub fn may_change(prompt: bool, is_admin: bool) -> bool`
  - Error texts: `"This app cannot be limited."`, `"Upload caps are not supported yet."`, `"Changing limits needs administrator approval."`, `"Could not change the firewall."`, `"Could not save the limit."`, `"Too many apps are limited."` (more than 200 rules), `"limits unavailable"`

- [ ] **Step 1: Write the failing tests.** `Fake` holds the applied set, a `problem` and a `fail` switch behind `Arc<Mutex<_>>`, so the test keeps a handle. `block(path)` builds a blocking `LimitRule`, `exists` is `|a| !a.0.contains("1.0.9")`.

| Test | Assertions |
|---|---|
| `only_admins_may_change_while_the_prompt_is_on` | `may_change(true, false)` is false, the other three combinations true |
| `a_block_is_applied_then_stored` | after `set`, fake and `reply().rules` hold it with `active: true` |
| `a_failed_firewall_change_stores_nothing` | `set` gives `"Could not change the firewall."`, `reply().rules` is empty |
| `refused_apps_and_caps_change_nothing` | svchost gives the first error text, `up_bps: Some(1)` the second, fake untouched |
| `reconcile_adds_missing_rules_and_removes_leftovers` | with `owns_rules` true, a stored rule is applied and an unknown applied one removed |
| `a_second_service_removes_nothing` | with `owns_rules` false, the unknown applied rule stays |
| `a_new_version_keeps_the_block` | block `...app-1.0.9\a.exe`, `claim_follow` of `...app-1.0.10\a.exe` is true then false, after `follow` only the new path is stored and applied |
| `unblocking_removes_every_version` | two stored versions that both exist, `remove` of one clears both, `claim_follow` is then false |
| `a_firewall_that_is_off_shows_nothing_active` | with a fake problem, every rule has `active: false` and `reply().problem` carries the text |
| `an_unapplied_rule_is_not_active` | stored but not applied gives `active: false` |

- [ ] **Step 2: Run `cargo test -p sluice-daemon limits`**, expect FAIL.
- [ ] **Step 3: Implement.** Apply to the firewall first, then save, and undo the rule if saving fails. The stored name comes from `Store::app_name`, else the file stem. If `Store::limits` fails, `reconcile` does nothing and `reply` gives `"limits unavailable"`. `reply` reuses the applied set and problem for 10 s unless a change happened.
- [ ] **Step 4: Run `cargo test -p sluice-daemon limits`**, expect PASS.
- [ ] **Step 5: Commit** `feat: keep limit rules in the service`

---

### Task 7: Serve the requests

**Files:**
- Modify: `crates/sluice-daemon/src/server.rs`, `crates/sluice-daemon/src/main.rs`, `crates/sluice-daemon/Cargo.toml` (`sluice-limit-win` for Windows)

**Interfaces:**
- Consumes: `Limits`, `transport::Caller`
- Produces: `serve_client<S: AsyncRead + AsyncWrite + Unpin + Caller>(stream, snapshots, connections, history, limits: Option<Limits>)`, same new last argument on `run`

- [ ] **Step 1: Write the failing tests** in `server.rs`. Add a wrapper `Admin(DuplexStream)` whose `is_admin` is `true`. Cases: a plain client's `SetLimit` gets `Error` with the approval text and nothing is applied. `Admin` gets `Ok`. After `Admin` sends `SetLimitPrompt { on: false }`, a plain client's `SetLimit` gets `Ok`, and its `SetLimitPrompt` still gets the approval error. With `limits: None`, `Limits` and `SetLimit` get `"limits unavailable"`.
- [ ] **Step 2: Run `cargo test -p sluice-daemon server`**, expect FAIL.
- [ ] **Step 3: Implement.** Call `is_admin` after the request is read, for each change. Run `Limits` methods on `spawn_blocking`. In `serve`, build `Limits` only when history opened, on Windows, with `owns_rules = datadir::is_default()`, and run `reconcile` on a blocking thread. In the tick, for each resolved app, `claim_follow` then `spawn_blocking` `follow` with `Path::exists`.
- [ ] **Step 4: Run `cargo test`** and clippy, expect PASS.
- [ ] **Step 5: Commit** `feat: serve limit changes`

---

### Task 8: Command line, uninstall and installer check

**Files:**
- Modify: `crates/sluice-daemon/src/cli.rs`, `crates/sluice-daemon/src/service.rs`, `scripts/installer-check.ps1`

**Interfaces:**
- Consumes: `client::change_limits`, `WindowsLimiter::remove_all`, `sluice_capture_win::process::normalise_path`
- Produces: `sluiced limit block <path>`, `sluiced limit unblock <path>`, `sluiced limit prompt on|off`, parsed to `Command::Limit(LimitCommand)` with `enum LimitCommand { Block(String), Unblock(String), Prompt(bool) }`. Exit 0 on success, 1 on refusal or failure, 3 without admin

- [ ] **Step 1: Write the failing tests** in `cli.rs`: the three forms parse, a path with spaces arrives whole, and `limit`, `limit block`, `limit block a b`, `limit prompt maybe` are usage errors.
- [ ] **Step 2: Run `cargo test -p sluice-daemon cli`**, expect FAIL.
- [ ] **Step 3: Implement.** Add the forms to `USAGE`. `service::run` sends the request through a current-thread runtime and prints the service's message on failure. In `uninstall_command`, after the service is removed, call `remove_all` only when the name is `SERVICE_NAME` and `datadir::is_default()`. A failure there prints a warning and does not stop the uninstall.
- [ ] **Step 4: Run `cargo test -p sluice-daemon`**, expect PASS.
- [ ] **Step 5: Extend `scripts/installer-check.ps1`:** after install, `sluiced limit block C:\Windows\System32\curl.exe` and expect 2 rules from `Get-NetFirewallRule -Group Sluice`. After the upgrade, still 2. After the uninstall, none. After a reinstall with history kept, 2 again, then uninstall with purge, none.
- [ ] **Step 6: Commit** `feat: block from the command line and clean up on uninstall`

---

### Task 9: App commands

**Files:**
- Create: `app/src-tauri/src/limits.rs` (tests inside)
- Modify: `app/src-tauri/src/main.rs`, `app/src-tauri/src/elevate.rs` (`run`, `launch_elevated` become `pub(crate)`), `app/src-tauri/Cargo.toml` (`sluice-core`)

**Interfaces:**
- Consumes: `elevate::Elevated`, `service::registered_exe`, the client functions, `limitable`
- Produces:
  - `#[serde(tag = "kind", rename_all = "snake_case")] enum Change { Block { app: String }, Unblock { app: String }, Prompt { on: bool } }`
  - `fn arguments(change: &Change) -> Option<String>`
  - commands `limits_list() -> Result<LimitsReply, String>`, `limits_change(change: Change) -> Elevated`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_elevated_command_line_is_built_only_from_checked_values() {
    let block = |app: &str| arguments(&Change::Block { app: app.into() });
    assert_eq!(block(r"c:\program files\a b.exe").unwrap(), r#"limit block "c:\program files\a b.exe""#);
    for bad in ["c:\\a.exe\" prompt off \"", r"c:\dir\", "system", "c:\\a\r\n.exe"] {
        assert_eq!(block(bad), None, "{bad:?}");
    }
    assert_eq!(arguments(&Change::Prompt { on: false }).unwrap(), "limit prompt off");
}
```

- [ ] **Step 2: Run `cargo test -p sluice-app limits`**, expect FAIL.
- [ ] **Step 3: Implement.** A refused value gives `Failed { code: 2 }`. For `Block` and `Unblock`, ask the service for `prompt` first. Off: send over the pipe with no elevation, `Ok` is `Done`, an error is `Failed { code: 1 }`. On, and always for `Prompt`: run the registered `sluiced.exe` elevated.
- [ ] **Step 4: Run `cargo test -p sluice-app`**, expect PASS.
- [ ] **Step 5: Commit** `feat: change limits from the app`

---

### Task 10: Front-end logic

**Files:**
- Create: `app/src/limits.ts`, `app/src/limits.test.ts`, `app/src/limitsStore.ts`
- Modify: `app/src/types.ts` (`LimitStatus`, `LimitsReply`, `LimitChange` mirroring Task 4 and Task 9)

**Interfaces:**
- Produces:
  - `limitable(app: string): boolean` (the rules of Task 1)
  - `limitOf(reply: LimitsReply | null, app: string): LimitStatus | undefined`
  - `withLimited(apps: AppStat[], reply: LimitsReply | null): AppStat[]` (adds zero-traffic rows for limited apps not listed)
  - `blockedNote(reply: LimitsReply | null): string | null` (`"2 blocked"`, or `null` for none)
  - `changeFailed(name: string, block: boolean, result: Elevated): string | null`
  - `BLOCK_HINT`, `STOPPED_NOTE`, `promptHelper(on: boolean): string`
  - store: `limits()` signal, `pending()` (app id being changed, or `null`), `refreshLimits()`, `changeLimit(change, name)`

- [ ] **Step 1: Write the failing tests**

```ts
assert.equal(limitable("c:\\games\\x.exe"), true);
assert.equal(limitable("system"), false);
assert.equal(limitable("c:\\windows\\system32\\svchost.exe"), false);
assert.equal(changeFailed("Steam", true, { result: "done" }), null);
assert.equal(changeFailed("Steam", true, { result: "cancelled" }), "Block was cancelled.");
assert.equal(changeFailed("Steam", false, { result: "failed", code: 1 }), "Could not unblock Steam (code 1).");
assert.equal(changeFailed("Steam", true, { result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.");
assert.equal(BLOCK_HINT, "Cuts this program off. Windows still does name lookups and background downloads for it.");
assert.equal(STOPPED_NOTE, "Blocked apps stay blocked while the service is stopped.");
assert.equal(promptHelper(true), "Windows asks before any block is added or removed.");
assert.equal(promptHelper(false), "Any program you run can block or unblock apps.");
```

Also: `withLimited` keeps listed apps unchanged, appends a blocked app that is not listed with all rates and totals 0, and returns the same array for a `null` reply. No exported text holds a semicolon.

- [ ] **Step 2: Run `pnpm --filter sluice-app test`**, expect FAIL.
- [ ] **Step 3: Implement.** `changeLimit` does nothing while one is pending, shows `changeFailed` through `showToast(message, ...)`, then calls `refreshLimits`. A failed refresh sets `limits()` to `null`.
- [ ] **Step 4: Run `pnpm --filter sluice-app test`**, expect PASS.
- [ ] **Step 5: Commit** `feat: track limits in the front end`

---

### Task 11: Switches, card and setting

**Files:**
- Create: `app/src/BlockSwitch.tsx`
- Modify: `app/src/SettingsParts.tsx` (`Switch` gains `label?: string` as `aria-label`), `app/src/App.tsx`, `app/src/views/Apps.tsx`, `app/src/views/Live.tsx`, `app/src/views/Settings.tsx`, `app/src/styles.css`, `app/src/settings.ts`, `app/src/settings.test.ts`

**Interfaces:**
- Consumes: Task 10

- [ ] **Step 1: Wire the data.** `App.tsx` calls `refreshLimits` when connected and every 5 s while connected, and passes `filterApps(withLimited(...), query())` to Apps.
- [ ] **Step 2: `BlockSwitch`.** Checked only when the rule is `active`. Nothing for an app that is not `limitable`. Disabled when not connected, when `limits()` is `null`, or while `pending()`. `aria-label` `"Block <name>"`, `title` `BLOCK_HINT`. A rule that is stored but not active shows "Block is not in effect" and a "Remove" button.
- [ ] **Step 3: Screens.** A "Block" column in Apps and in Top apps. A "Limited apps" stat card with `blockedNote` that opens Apps, present only when the note is not `null`. In the narrow two-column layout a lone last card spans the row. Show `limits().problem` above the Apps table.
- [ ] **Step 4: Settings.** A card `settings-limits` titled "Limits" with one row "Ask for admin approval to change limits" (switch `settings-limit-prompt`, helper `promptHelper`), updated only after the service confirms. When any rule exists, the Service card shows `STOPPED_NOTE`, and the uninstall confirmation adds "Blocks are lifted."
- [ ] **Step 5: Run `pnpm --filter sluice-app test` and `pnpm app:build`**, expect PASS.
- [ ] **Step 6: Check in a browser** (`pnpm --filter sluice-app dev`): the switches show disabled, both themes, a narrow window.
- [ ] **Step 7: Commit** `feat: add the block switch`

---

### Task 12: Docs, hand checks and the pull request

**Files:**
- Modify: `README.md`, `docs/superpowers/specs/2026-12-16-sluice-v1-design.md` (roadmap row 4 status), `docs/superpowers/specs/2026-12-22-limiting-design.md`

- [ ] **Step 1:** Add blocking to the README feature list, with the limit on name lookups and background downloads. Commit `docs: describe blocking`.
- [ ] **Step 2: Check by hand** with an installed build (needs admin prompts, so ask the user): block and unblock a copy of `curl.exe`, decline a prompt, turn the prompt off and back on, restart Windows, stop the service, turn Windows Firewall off and on, block one Store app. If the Store app is not cut off, make `c:\program files\windowsapps\` not limitable in Task 1 and Task 10, with tests.
- [ ] **Step 3: Measure** the service with 20 blocked apps: under 30 MB and 1% CPU.
- [ ] **Step 4:** Record the results in the spec, push, and open the PR `feat: block apps from the network`, saying what was checked and what was not.
