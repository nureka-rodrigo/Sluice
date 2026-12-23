// Pure helpers for the history ranges, the month total and CSV export. No
// Solid, Tauri or uPlot imports, so Node's type stripping can run the tests
// without a bundler.
import { windowBucket } from "./scrubberData.ts";
import type { HistoryBucket, HistoryQuery, HistoryReply, RecentReply, TrafficFilter, TrafficQuery, TrafficReply } from "./types";

const MINUTE = 60;
const HOUR = 3600;
const DAY = 86400;

export type RangeId = "5m" | "1h" | "24h" | "7d" | "30d" | "1y";

interface RangeSpec {
  label: string;
  /** How far back the range reaches, in days (day buckets) or seconds. */
  seconds: number;
  /** Bucket length in seconds. */
  bucket: number;
}

const RANGES: Record<RangeId, RangeSpec> = {
  "5m": { label: "5 m", seconds: 5 * MINUTE, bucket: MINUTE },
  "1h": { label: "1 h", seconds: HOUR, bucket: MINUTE },
  "24h": { label: "24 h", seconds: DAY, bucket: 5 * MINUTE },
  "7d": { label: "7 d", seconds: 7 * DAY, bucket: 30 * MINUTE },
  "30d": { label: "30 d", seconds: 30 * DAY, bucket: DAY },
  "1y": { label: "1 y", seconds: 365 * DAY, bucket: DAY },
};

export function rangeLabel(id: RangeId): string {
  return RANGES[id].label;
}

/** How far back a range reaches, in seconds. */
export function rangeSecs(id: RangeId): number {
  return RANGES[id].seconds;
}

/** Bucket length of a range, in seconds. */
export function bucketSecs(id: RangeId): number {
  return RANGES[id].bucket;
}

/** Local time minus UTC, in seconds, at `d`. */
export function utcOffsetSecs(d: Date): number {
  return -d.getTimezoneOffset() * 60;
}

/** Unix seconds of local noon on the calendar day `daysBack` before `now`'s. Noon, so a daylight-saving shift cannot move it onto another date. */
function localNoon(now: Date, daysBack: number): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysBack, 12).getTime() / 1000;
}

/**
 * The request for a range ending at `now`. Minute ranges end now and start a
 * whole number of buckets back; day ranges cover that many local days up to
 * and including today.
 */
export function rangeQuery(id: RangeId, now: Date, app: string | null = null): HistoryQuery {
  const { seconds, bucket } = RANGES[id];
  const end = Math.floor(now.getTime() / 1000);
  const offset = utcOffsetSecs(now);
  const start = bucket >= DAY ? localNoon(now, seconds / DAY - 1) : Math.floor((end - seconds) / bucket) * bucket;
  return { start, end, bucket_secs: bucket, utc_offset_secs: offset, app };
}

/** No filter: every app, host and traffic type, internet and local. */
export const NO_FILTER: TrafficFilter = { apps: [], hosts: [], kinds: [], scope: null };

/**
 * The traffic request for a range ending at `now`, same window as
 * [`rangeQuery`]. The service may answer with coarser buckets than asked (an
 * hour for windows older than a day), and says so in its reply.
 */
export function trafficQuery(id: RangeId, now: Date, filter: TrafficFilter = NO_FILTER): TrafficQuery {
  const { start, end, bucket_secs, utc_offset_secs } = rangeQuery(id, now);
  return { start, end, bucket_secs, utc_offset_secs, filter };
}

/**
 * The traffic request for a window the user picked on the scrubber. `to` is
 * null while it runs up to now. The bucket fits the window's length.
 */
export function windowQuery(from: number, to: number | null, now: Date, filter: TrafficFilter = NO_FILTER): TrafficQuery {
  const end = to ?? Math.floor(now.getTime() / 1000);
  return {
    start: from,
    // At least a minute, so a window picked a moment ago is never empty.
    end: Math.max(end, from + MINUTE),
    bucket_secs: windowBucket(end - from),
    utc_offset_secs: utcOffsetSecs(now),
    filter,
  };
}

/** The request behind "This month": local days from the 1st to today. */
export function monthQuery(now: Date): HistoryQuery {
  return daysFrom(new Date(now.getFullYear(), now.getMonth(), 1, 12), now);
}

/** The request behind "Used today". */
export function todayQuery(now: Date): HistoryQuery {
  return daysFrom(new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12), now);
}

/** Whole local days, from the one that `noon` is in. Noon is that day in summer and winter time alike. */
function daysFrom(noon: Date, now: Date): HistoryQuery {
  const start = noon.getTime() / 1000;
  return {
    start,
    // Before noon today's start is still to come, and an end must follow it. The day counts as a whole.
    end: Math.max(Math.floor(now.getTime() / 1000), start + 1),
    bucket_secs: DAY,
    utc_offset_secs: utcOffsetSecs(now),
    app: null,
  };
}

/** Total bytes over every bucket of a reply. */
export function totals(reply: { buckets: HistoryBucket[] }): { up: number; down: number } {
  let up = 0;
  let down = 0;
  for (const b of reply.buckets) {
    up += b.up;
    down += b.down;
  }
  return { up, down };
}

/**
 * Chart series for a reply: bucket start in seconds, and the bucket's average
 * speed in bits per second. The bucket still filling (it ends after `nowS`)
 * is averaged over the time that has passed in it, but over at least 10 s, so
 * a fresh bucket does not read as a dip or jump around on its first seconds.
 */
export function replySeries(
  reply: { buckets: HistoryBucket[] },
  bucket: number,
  nowS: number = Number.POSITIVE_INFINITY,
): { t: number[]; down: number[]; up: number[] } {
  // Never more than half a bucket, so a fine bucket's first seconds are not stretched over its whole length.
  const floor = Math.min(MIN_PARTIAL_SPAN, bucket / 2);
  const span = (start: number) => (start + bucket > nowS ? Math.min(bucket, Math.max(floor, nowS - start)) : bucket);
  return {
    t: reply.buckets.map((b) => b.start),
    down: reply.buckets.map((b) => (b.down * 8) / span(b.start)),
    up: reply.buckets.map((b) => (b.up * 8) / span(b.start)),
  };
}

/**
 * The window of the fine graph and the buckets in it: the last `seconds`
 * ending where the newest bucket ends, whole buckets only. The window is
 * fixed to that length even when the service has not been counting that long,
 * so the axis always shows the same stretch of time and the unwatched part
 * stays empty. Null when there is no bucket.
 */
export function recentWindow(
  reply: Pick<RecentReply, "bucket_secs" | "buckets">,
  seconds: number,
): { buckets: HistoryBucket[]; window: [number, number] } | null {
  const last = reply.buckets[reply.buckets.length - 1];
  if (!last) return null;
  const end = last.start + reply.bucket_secs;
  const start = end - seconds;
  return { buckets: reply.buckets.filter((b) => b.start >= start), window: [start, end] };
}

/** The shortest stretch a still-filling bucket is averaged over, in seconds. */
const MIN_PARTIAL_SPAN = 10;

/** The first of the month as "Dec 1", for the card note. */
export function monthStartLabel(now: Date): string {
  return new Date(now.getFullYear(), now.getMonth(), 1).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Local `YYYY-MM-DD`, or `YYYY-MM-DD HH:MM` for buckets shorter than a day. */
export function bucketTime(unixS: number, bucket: number): string {
  const d = new Date(unixS * 1000);
  const date = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  return bucket >= DAY ? date : `${date} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/**
 * One CSV field. Quoted when it holds a comma, quote or line break. A field
 * that starts like a spreadsheet formula gets a leading apostrophe, so an app
 * called `=cmd|...` stays text when the file is opened.
 */
export function csvField(value: string): string {
  const safe = /^[=+\-@\t\r]/.test(value) ? `'${value}` : value;
  return /[",\r\n]/.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
}

/** The chart's buckets as CSV, in bytes so the file adds up exactly. */
export function bucketsCsv(reply: { buckets: HistoryBucket[] }, bucket: number): string {
  const rows = reply.buckets.map((b) => `${bucketTime(b.start, bucket)},${b.down},${b.up}`);
  return ["start,down_bytes,up_bytes", ...rows].join("\r\n") + "\r\n";
}

/** The per-app totals as CSV, in bytes. */
export function appsCsv(reply: Pick<HistoryReply, "apps">): string {
  const rows = reply.apps.map((a) => [csvField(a.app), csvField(a.name), a.down, a.up].join(","));
  return ["app,name,down_bytes,up_bytes", ...rows].join("\r\n") + "\r\n";
}

/** The per-host totals as CSV, in bytes, with the app that moved the most. */
export function hostsCsv(reply: Pick<TrafficReply, "hosts">): string {
  const rows = reply.hosts.map((h) => [csvField(h.host), csvField(h.top_app_name), h.down, h.up].join(","));
  return ["host,top_app,down_bytes,up_bytes", ...rows].join("\r\n") + "\r\n";
}

/** The per-traffic-type totals as CSV, in bytes. */
export function kindsCsv(reply: Pick<TrafficReply, "kinds">): string {
  const rows = reply.kinds.map((k) => [csvField(k.kind), k.down, k.up].join(","));
  return ["traffic_type,down_bytes,up_bytes", ...rows].join("\r\n") + "\r\n";
}

/**
 * Everything the view's reply holds, with times in unix seconds and sizes in
 * bytes. `filter` says what was picked: the list of one kind ignores its own
 * pick, as on screen.
 */
export function viewJson(reply: TrafficReply, filter: TrafficFilter): string {
  const { bucket_secs, buckets, apps, hosts, kinds, scopes } = reply;
  // The window the buckets cover.
  const start = buckets[0]?.start ?? null;
  const end = buckets.length > 0 ? buckets[buckets.length - 1].start + bucket_secs : null;
  const out = { start, end, filter, bucket_secs, buckets, apps, hosts, types: kinds, scopes };
  return `${JSON.stringify(out, null, 2)}\n`;
}

export type ExportKind = "usage" | "apps" | "hosts" | "types" | "all";

/** A file name for an export: `sluice-<what>-<range>-<date>.csv` (`.json` for all), with `selection` for a window picked on the scrubber. */
export function exportName(what: ExportKind, range: RangeId | "selection", now: Date): string {
  const date = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
  return `sluice-${what}-${range}-${date}.${what === "all" ? "json" : "csv"}`;
}
