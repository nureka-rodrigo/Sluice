# An address for each host (world map, PR 1)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The service keeps the last address of each named internet host and sends it with every host of a traffic reply, so the app can tell its country.

**Architecture:** The tick already has the address when it records a flow. The buffer keeps the last one per host, the store writes it into a table beside `hosts`, and the reply carries it out. The app only learns the new fields here. The map comes in PR 2.

**Tech Stack:** Rust (`rusqlite`, `serde`), TypeScript types.

**Spec:** `docs/superpowers/specs/2026-12-27-world-map-design.md`, section Service.

## Global Constraints

- `SCHEMA_VERSION` 12, `PROTOCOL_VERSION` 18.
- New columns go into a new table, never into an existing one.
- Exports and `sluice history --json` keep the fields they have.
- No address is kept for local hosts, for hosts named by their address, or for "(not attributed)" and "Other hosts".
- The host filter takes `MAX_APP_ROWS` (500) entries, apps and types `MAX_FILTER_ENTRIES` (32).
- No `unwrap()` in the daemon outside tests. Nothing on the capture path.

## Review Focus

- A host whose address changes within a minute or between minutes: the last one counts (tasks 1 and 2).
- An upgrade from schema 11 with history in it: everything is still there, hosts have no address until they are seen again (task 1).
- A host only in the minute in progress: it has its address in the reply, and nothing of it is stored (task 1).
- A name on the local network, such as a NAS: it is said to be local, and has no address (tasks 1 and 2).
- A damaged address in the database: the host is listed without one (task 1).

### Task 1: Store

**Files:** `crates/sluice-store/src/lib.rs`, `crates/sluice-store/src/traffic.rs`, test helpers in `crates/sluice-store/src/alerts.rs`.

**Produces:** `TrafficRow.ip: Option<IpAddr>`, `HostUsage.ip: Option<IpAddr>`, `HostUsage.scope: Scope`, `MAX_FILTER_HOSTS: usize`.

- [x] Tests: `a_host_keeps_its_last_address`, `a_host_says_where_it_is`, `an_open_minute_brings_its_address_and_leaves_none`, `a_damaged_address_is_none`, `a_forgotten_host_takes_its_address_along`, `a_version_11_database_gains_the_addresses`, `as_many_hosts_as_a_reply_lists_can_be_filtered_on` (500 pass, 501 are refused, 33 apps are refused).
- [x] See them fail, then add the table `host_ips (host_id INTEGER PRIMARY KEY REFERENCES hosts(id) ON DELETE CASCADE, ip TEXT NOT NULL)`, write it from `write_rows` only when it differs, and read it in `traffic_hosts`. A host with any internet traffic is `Internet`.
- [x] `cargo test -p sluice-store` passes. Commit.

### Task 2: Daemon and protocol

**Files:** `crates/sluice-daemon/src/traffic.rs`, `crates/sluice-daemon/src/history.rs`, `crates/sluice-ipc/src/lib.rs`, test helpers in `crates/sluice-daemon/src/alerts.rs` and `limits.rs`.

**Consumes:** task 1. **Produces:** `TrafficEntry.ip: Option<IpAddr>`, `sluice_ipc::TrafficHost { ip: Option<IpAddr>, scope: Option<Scope>, .. }`, where no scope means that no connection accounted for the bytes.

- [x] Tests: `a_named_internet_host_keeps_its_last_address`, `local_and_unnamed_hosts_keep_none`, the address and the scope in `written_traffic_can_be_queried` and `the_minute_in_progress_is_in_a_traffic_query_and_not_stored`, both fields in the round trip and in the worst case that must fit a frame.
- [x] See them fail, then keep the last address per host in `TrafficBuffer`, cleared with the minute, and pass it through both row mappings and `traffic_reply`.
- [x] `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all -- --check` pass. Commit.

### Task 3: App types and demo

**Files:** `app/src/types.ts`, `app/src/demo/pc.ts`, `app/src/demo/pc.test.ts`.

- [x] Test: in the made-up PC a named internet host has its address, and `nas.local` is local without one.
- [x] `TrafficHost` gains `ip: string | null` and `scope: "internet" | "local" | null`, and the demo fills them.
- [x] `pnpm --filter sluice-app test` and `pnpm --filter sluice-app build` pass. Commit.
