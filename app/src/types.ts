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

export interface Snapshot {
  unix_ms: number;
  apps: AppStat[];
}

// Mirrors the Tauri backend's DaemonStatus (serde tag "state").
export type DaemonStatus =
  | { state: "connected" }
  | { state: "not_running" }
  | { state: "version_mismatch"; daemon_version: string; client_version: string };
