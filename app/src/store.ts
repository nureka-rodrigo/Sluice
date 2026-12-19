// The app's data model and the pure reducers that update it from daemon
// events. No Tauri or Solid imports (and only type-only imports from other
// modules), so Node's type stripping can run the tests without a bundler.
import { pushSnapshot } from "./history.ts";
import type { DaemonStatus, Snapshot } from "./types";

/** Chart samples kept: 10 minutes at one a second. */
export const SERIES_LEN = 600;

/** Total speed over time: `t` in seconds, `down` and `up` in bits per second. */
export interface Series {
  t: number[];
  down: number[];
  up: number[];
}

export type View = "live" | "apps" | "connections" | "traffic" | "settings";

export interface State {
  snap: Snapshot;
  status: DaemonStatus | null;
  series: Series;
  /** App id -> combined speed samples, for the sparklines. */
  spark: Map<string, number[]>;
}

const NO_PEAK = { bps: 0, unix_ms: 0 };

/** What the screens show when there is no data. */
export const EMPTY: Snapshot = {
  unix_ms: 0,
  apps: [],
  peak_today: { down: NO_PEAK, up: NO_PEAK },
  session_total: { up: 0, down: 0 },
  daemon: { mem_bytes: 0, cpu_pct: 0 },
  connections: { total: 0, apps: 0 },
};

export const EMPTY_SERIES: Series = { t: [], down: [], up: [] };

function keep<T>(xs: T[], x: T): T[] {
  const next = [...xs, x];
  return next.length > SERIES_LEN ? next.slice(-SERIES_LEN) : next;
}

/** Take a new snapshot: the chart gets one more point and the sparklines advance. */
export function onSnapshot(s: State, snap: Snapshot): State {
  let down = 0;
  let up = 0;
  for (const a of snap.apps) {
    down += a.rate.down_bps;
    up += a.rate.up_bps;
  }
  return {
    ...s,
    snap,
    series: {
      t: keep(s.series.t, snap.unix_ms / 1000),
      // Rates arrive in bytes per second; the screens show bits.
      down: keep(s.series.down, down * 8),
      up: keep(s.series.up, up * 8),
    },
    spark: pushSnapshot(s.spark, snap),
  };
}

/** Take a new service status. No snapshots arrive while disconnected, so drop the old data. */
export function onStatus(s: State, status: DaemonStatus): State {
  if (status.state === "connected") return { ...s, status };
  return { ...s, status, snap: EMPTY, series: EMPTY_SERIES, spark: new Map() };
}
