// Mirrors sluice-ipc's Snapshot/AppStat. Keep in sync with crates/sluice-ipc.
export interface Rate {
  up_bps: number;
  down_bps: number;
}

export interface Counter {
  up: number;
  down: number;
}

export interface AppStat {
  app: string;
  name: string;
  pids: number[];
  rate: Rate;
  total: Counter;
}

// A rate peak; unix_ms 0 means no peak yet.
export interface Peak {
  bps: number;
  unix_ms: number;
}

export interface PeakToday {
  down: Peak;
  up: Peak;
}

export interface DaemonStats {
  mem_bytes: number;
  cpu_pct: number;
}

// Open connections counted (listeners and closed rows excluded) and the
// distinct apps owning them.
export interface ConnectionCounts {
  total: number;
  apps: number;
}

export interface Snapshot {
  unix_ms: number;
  apps: AppStat[];
  peak_today: PeakToday;
  // Bytes of every app since sluiced started, idle ones included.
  session_total: Counter;
  daemon: DaemonStats;
  connections: ConnectionCounts;
}

// Mirrors sluice-ipc's Connection and ConnectionsFrame (no serde renames).
export type ConnState =
  | "established"
  | "syn_sent"
  | "syn_received"
  | "fin_wait1"
  | "fin_wait2"
  | "close_wait"
  | "closing"
  | "last_ack"
  | "listening"
  | "open"
  | "closed";

export interface Connection {
  /** App id: the executable path, as in AppStat. */
  app: string;
  name: string;
  pid: number;
  transport: "tcp" | "udp";
  state: ConnState;
  local_port: number;
  /** Null for a listening socket. */
  remote_ip: string | null;
  remote_port: number | null;
  /** The name an app looked up for remote_ip, when known. */
  host: string | null;
  /** Null for a listening socket. */
  scope: "internet" | "local" | null;
  /** Bytes per second. */
  rate: Rate;
  first_seen_ms: number;
  /** Already open when sluiced started, so `first_seen_ms` is a lower bound. */
  before_start: boolean;
  /** The host is on the downloaded list. Added by the app. */
  listed?: boolean;
  /** Two letters, added by the app from the downloaded list. */
  country?: string;
  /** Added by the app to the row of a process that runs services, never sent by the service. */
  services?: string[];
}

export interface ConnectionsFrame {
  unix_ms: number;
  rows: Connection[];
  /** Rows left out by the 2,000-row cap or the frame size guard. */
  omitted: number;
  /** Packets of flows the full flow table could not hold, plus rows the tracker had no room for: a full-table signal, not a count of flows. */
  untracked: number;
}

// Mirrors the Tauri backend's DaemonStatus (serde tag "state").
export type DaemonStatus =
  | { state: "connected" }
  | { state: "not_running" }
  | {
      state: "version_mismatch";
      daemon_version: string;
      daemon_protocol: number;
      client_version: string;
      client_protocol: number;
    };

// Mirrors sluice-ipc's HistoryQuery and HistoryReply (the Tauri command
// `history_query`). Times are unix seconds; sums are bytes.
export interface HistoryQuery {
  start: number;
  end: number;
  /** A multiple of 60; from one day up, a multiple of 86400 (local days). */
  bucket_secs: number;
  /** Local time minus UTC, in seconds. */
  utc_offset_secs: number;
  /** Narrow the buckets (not the app list) to one app. */
  app: string | null;
}

export interface HistoryBucket {
  /** A day bucket starts at local midnight. */
  start: number;
  up: number;
  down: number;
}

export interface HistoryApp {
  /** App id (executable path); empty for the "Other" row. */
  app: string;
  name: string;
  up: number;
  down: number;
}

export interface HistoryReply {
  buckets: HistoryBucket[];
  /** Busiest first; adds up to the buckets when the query had no app. */
  apps: HistoryApp[];
}

// Mirrors sluice-ipc's TrafficQuery and TrafficReply (the Tauri command
// `traffic_query`). Times are unix seconds; sums are bytes.
export interface TrafficFilter {
  /** App ids (executable paths). Empty lists mean no filter. */
  apps: string[];
  /** Host names as the hosts list shows them. */
  hosts: string[];
  /** Traffic type labels as the traffic type list shows them. */
  kinds: string[];
  scope: "internet" | "local" | null;
}

export interface TrafficQuery {
  start: number;
  end: number;
  /** The wanted bucket; the service may raise it (see `TrafficReply.bucket_secs`). */
  bucket_secs: number;
  /** Local time minus UTC, in seconds. */
  utc_offset_secs: number;
  filter: TrafficFilter;
}

// Mirrors sluice-ipc's RecentReply (the Tauri command `recent_query`): total
// traffic of the last few minutes in fine buckets, kept in memory by the service.
export interface RecentReply {
  /** Length of every bucket, in seconds. */
  bucket_secs: number;
  /** When the service began to count, in unix seconds. Earlier time is unknown, not quiet. */
  from: number;
  buckets: HistoryBucket[];
  /** Only when asked for. */
  rates: RecentRates | null;
}

/** Each app's rates over the last minutes, one value a second. */
export interface RecentRates {
  /** Unix milliseconds, oldest first. */
  at: number[];
  /** Busiest first. A last one with an empty id is all the others together. */
  apps: AppRates[];
}

/** Bytes per second at each time in `RecentRates.at`. */
export interface AppRates {
  app: string;
  name: string;
  up: number[];
  down: number[];
}

export interface ByteTotals {
  up: number;
  down: number;
}

export interface ScopeTotals {
  internet: ByteTotals;
  local: ByteTotals;
  /** Bytes no flow accounted for, so no address to judge. */
  unclassified: ByteTotals;
}

export interface TrafficHost {
  /** DNS name if one was seen, else the IP. */
  host: string;
  /** The last address seen behind the name of an internet host. Null when `host` is the address, and for older history. */
  ip: string | null;
  /** Null where no connection accounted for the bytes. */
  scope: "internet" | "local" | null;
  /** The app that moved the most bytes to it (empty when unknown). */
  top_app: string;
  top_app_name: string;
  up: number;
  down: number;
}

export interface TrafficKind {
  kind: string;
  up: number;
  down: number;
}

export interface TrafficReply {
  /** The bucket length actually used, at least what was asked. */
  bucket_secs: number;
  buckets: HistoryBucket[];
  /** Each list is busiest first. */
  apps: HistoryApp[];
  hosts: TrafficHost[];
  kinds: TrafficKind[];
  scopes: ScopeTotals;
  /** The same traffic app by app. With every filter the streams add up to `buckets`. */
  streams: TrafficStream[];
}

/** One app's bytes in every bucket. The last may have an empty id: all the others together. */
export interface TrafficStream {
  app: string;
  name: string;
  up: number[];
  down: number[];
}

// Mirrors the Tauri backend's ServiceState (the command `service_state`): where
// the Sluice service is in the Windows Service Control Manager.
export type ServiceState = "not_installed" | "stopped" | "starting" | "running" | "stopping" | "unknown";

// Mirrors the Tauri backend's Elevated (the commands `setup_service` and
// `start_service`): how a run with a UAC prompt ended.
export type Elevated =
  | { result: "done" }
  | { result: "cancelled" }
  | { result: "failed"; code: number }
  | { result: "no_daemon_exe" };

// The names the `run_service_action` command accepts: each runs `sluiced.exe`
// with fixed arguments, elevated. Mirrors the Tauri backend's Action.
export type ElevatedAction = "setup" | "start" | "stop" | "uninstall" | "uninstall_purge";

// Mirrors sluice-ipc's LimitStatus and LimitsReply.
export interface LimitStatus {
  app: string;
  name: string;
  blocked: boolean;
  /** Upload cap in bytes per second. */
  up_bps: number | null;
  /** The block is in effect now. A stored block can fail to be. */
  active: boolean;
  /** The cap is in effect now. */
  cap_active: boolean;
  /** When the limit is in force. None is always. */
  schedule?: Schedule | null;
  /** Its schedule or its quota says it is not in force now. */
  waiting?: boolean;
  /** How much the app uses before the limit applies. */
  quota?: Quota | null;
  /** What it has used of the quota's day or month, in bytes. */
  used?: number;
  /** Sluice blocked it for being new, and nothing was chosen since. */
  for_new?: boolean;
}

/** How much of the network the lockdown rules block: `partial` is one direction. */
export type LockdownRules = "off" | "partial" | "on";

/** A saved set of limits. */
export interface Profile {
  name: string;
  /** How many programs it limits. */
  apps: number;
  /** The network it is switched to on, by name. */
  network: string | null;
}

export interface LimitsReply {
  rules: LimitStatus[];
  profiles?: Profile[];
  /** The name of the network this PC is on. */
  network?: string | null;
  /** Whether the user marked it as their own. `null` without a network, and on Windows, which marks them itself. */
  own_network?: boolean | null;
  /** Programs are blocked when they first go online. */
  block_new?: boolean;
  /** Unix seconds from which they are, during the first day. */
  block_new_from?: number | null;
  /** The user has cut everything off. */
  lockdown?: boolean;
  /** What is cut off now. */
  lockdown_state?: LockdownRules;
  /** Changes need admin approval. */
  prompt: boolean;
  /** Why no block works on this PC now. */
  problem: string | null;
  /** Why no upload cap works on this PC now. */
  cap_problem: string | null;
}

// Mirrors the Change the `limits_change` command accepts.
/** `sluice_core::Schedule`: when a limit is in force. */
export interface Schedule {
  /** Minutes after local midnight. An end before the start is on the next day. */
  from: number;
  to: number;
  /** Bit 0 is Monday. */
  days: number;
}

/** `sluice_core::Quota`: a limit waits until its app has used this much. */
export interface Quota {
  bytes: number;
  period: "day" | "month";
}

/** `sluice_core::Limit`: all that one app is held to. Times and an amount alone limit nothing. */
export interface WholeLimit {
  blocked: boolean;
  /** Upload cap in bytes per second. */
  up_bps: number | null;
  schedule: Schedule | null;
  quota: Quota | null;
}

export type LimitChange =
  | { kind: "set"; app: string; limit: WholeLimit }
  | { kind: "block"; app: string }
  | { kind: "unblock"; app: string }
  | { kind: "cap"; app: string; up_bps: number }
  | { kind: "uncap"; app: string }
  | { kind: "schedule"; app: string; schedule: Schedule | null }
  | { kind: "quota"; app: string; quota: Quota | null }
  | { kind: "lockdown"; on: boolean }
  | { kind: "block_new"; on: boolean }
  | { kind: "profile_save" | "profile_apply" | "profile_delete" | "profile_here" | "profile_away"; name: string }
  | { kind: "prompt"; on: boolean };

/** Mirrors the Tauri backend's Publisher (the command `app_signature`). Both empty means nothing is known. */
export interface Publisher {
  /** Who signed the program, or on Linux what it was installed from. */
  by: string | null;
  /** What is wrong with its signature. */
  note: string | null;
}

/** What the Rust side keeps in `prefs.json`. */
export interface Prefs {
  keep_in_tray: boolean;
  rate_unit: "bits" | "bytes";
  plan: Plan;
  notify_new_app: boolean;
  notify_upload: boolean;
  notify_system: boolean;
  notify_device: boolean;
  notify_weekly: boolean;
}

/** `sluice_ipc::Alert`. */
export interface Alert {
  id: number;
  /** Unix seconds. */
  at: number;
  /** For the last three, `app` is empty and `bytes`, when not 0, counts the new values. */
  kind: "new_app" | "unusual_upload" | "dns_changed" | "proxy_changed" | "hosts_changed" | "new_device";
  app: string;
  name: string;
  /** Bytes uploaded, for an unusual upload. */
  bytes: number;
  /** What stays the same when an update moves the program. */
  program?: string;
}

/** `plan.rs::Plan`. */
export interface Plan {
  enabled: boolean;
  allowance_bytes: number;
  /** Day of the month, 1 to 31. */
  reset_day: number;
  /** Local hour, 0 to 23. */
  reset_hour: number;
}

/** `plan.rs::PlanStatus`: the cycle in progress. Times are unix seconds. */
export interface PlanStatus {
  up: number;
  down: number;
  allowance: number;
  start: number;
  end: number;
  runs_out: number | null;
}
