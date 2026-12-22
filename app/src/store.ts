// The app's data model and the pure reducers that update it from daemon
// events. No Tauri or Solid imports (and only type-only imports from other
// modules), so Node's type stripping can run the tests without a bundler.
import { pushSnapshot } from "./history.ts";
import type { DaemonStatus, RecentReply, Snapshot } from "./types";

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
  /**
   * Set by a disconnect: the time of the newest sample from before it. The next
   * seed replaces the samples up to then with the service's history.
   */
  staleUntil?: number;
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

/**
 * Put the service's last few minutes in front of the chart's samples, so the
 * chart does not start empty each time the app opens. A bucket becomes one
 * point at its middle, in bits per second. Only whole buckets that ended before
 * the first live sample (or before `nowS` when there is none yet) are used: the
 * one still filling is covered by the live samples. Samples already in the
 * series are kept as they are, except those from before a disconnect: the
 * service's history covers that time, and the outage too.
 */
export function seedSeries(s: State, reply: Pick<RecentReply, "bucket_secs" | "buckets">, nowS: number): State {
  const { bucket_secs: len, buckets } = reply;
  if (!(len > 0)) return s;
  const { staleUntil } = s;
  // Where the samples that stay begin.
  let from = 0;
  if (staleUntil !== undefined) while (from < s.series.t.length && s.series.t[from] <= staleUntil) from++;
  const kept = from
    ? { t: s.series.t.slice(from), down: s.series.down.slice(from), up: s.series.up.slice(from) }
    : s.series;
  const limit = kept.t.length ? kept.t[0] : nowS;
  const whole = buckets.filter((b) => b.start + len <= limit);
  if (whole.length === 0) return s;
  const t = whole.map((b) => b.start + len / 2);
  const down = whole.map((b) => (b.down * 8) / len);
  const up = whole.map((b) => (b.up * 8) / len);
  const all = {
    t: [...t, ...kept.t],
    down: [...down, ...kept.down],
    up: [...up, ...kept.up],
  };
  const cut = Math.max(0, all.t.length - SERIES_LEN);
  const series = { t: all.t.slice(cut), down: all.down.slice(cut), up: all.up.slice(cut) };
  return { ...s, series, staleUntil: undefined };
}

/**
 * Take a new service status. No snapshots arrive while disconnected, so drop the
 * current figures. The chart's samples stay: a restart should not blank it.
 */
export function onStatus(s: State, status: DaemonStatus): State {
  if (status.state === "connected") return { ...s, status };
  return { ...s, status, snap: EMPTY, spark: new Map(), staleUntil: s.series.t.at(-1) };
}
