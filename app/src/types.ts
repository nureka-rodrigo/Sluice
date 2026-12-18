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
