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

export interface Snapshot {
  unix_ms: number;
  apps: AppStat[];
  peak_today: PeakToday;
  // Bytes of every app since sluiced started, idle ones included.
  session_total: Counter;
  daemon: DaemonStats;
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
