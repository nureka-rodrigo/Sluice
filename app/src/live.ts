// Pure helpers for the Live screen. No Solid, Tauri or uPlot imports, so
// Node's type stripping can run the tests without a bundler.
import { formatClock, formatRate, type RateUnit } from "./format.ts";
import type { AppStat, ConnectionCounts, Peak } from "./types";

/** The footnote under a rate card: the day's peak and when it happened. `p.bps` is bytes per second. */
export function peakLine(p: Peak, unit: RateUnit = "bits"): string {
  if (p.bps === 0) return "No traffic yet today";
  return `Peak today ${formatRate(p.bps, unit)} · ${formatClock(p.unix_ms)}`;
}

/** "across 6 apps", "across 1 app". */
export function appsLine(n: number): string {
  return `across ${n} ${n === 1 ? "app" : "apps"}`;
}

/** What the Active connections card shows: a placeholder rather than a 0 when nothing is counted. */
export function connectionsCard(c: ConnectionCounts, connected: boolean): { value: string; note: string } {
  if (c.total === 0) return { value: "—", note: connected ? "No open connections" : "Service not running" };
  return { value: String(c.total), note: appsLine(c.apps) };
}

/** The first `n` apps; the snapshot is already busiest-first. */
export function topApps(apps: AppStat[], n: number): AppStat[] {
  return apps.slice(0, n);
}

/** First letter or digit of a name, upper-cased; "?" when it has none. */
export function avatarLetter(name: string): string {
  const m = name.match(/[\p{L}\p{N}]/u);
  return m ? m[0].toUpperCase() : "?";
}

/** A `#rrggbb` colour at the given alpha as `rgba()`, for canvas fills; anything else is returned as is. */
export function withAlpha(hex: string, alpha: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

const NICE = [1, 2, 2.5, 5];

/**
 * The chart's y axis for a peak in the display unit (bits per second, or bytes
 * per second when `unit` is bytes): the smallest nice step
 * (1, 2, 2.5 or 5 times a power of ten) that puts the peak plus 5% headroom
 * within 5 steps, and the top, a whole number of steps up. Without traffic it
 * is 8 Kbps (1 KB/s), so an idle chart still has a scale.
 */
export function yScale(max: number, unit: RateUnit = "bits"): { top: number; step: number } {
  if (!(max > 0)) return unit === "bytes" ? { top: 1000, step: 250 } : { top: 8000, step: 2000 };
  const target = max * 1.05;
  const first = Math.max(0, Math.floor(Math.log10(target)) - 1);
  for (let e = first; ; e++) {
    for (const m of NICE) {
      const step = m * 10 ** e;
      const n = Math.ceil(target / step);
      if (n <= 5) return { top: n * step, step };
    }
  }
}

const RATE_UNITS = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];
const BYTE_UNITS = ["B/s", "KB/s", "MB/s", "GB/s", "TB/s"];

/**
 * A y-axis tick, given in the display unit, in the prefix that suits its own
 * size ("250 Kbps", "1.25 MB/s"). Zero has no size of its own, so it takes
 * the prefix of the axis top, `unitOf` ("0 Mbps").
 */
export function axisRate(value: number, unitOf: number, unit: RateUnit = "bits"): string {
  const labels = unit === "bytes" ? BYTE_UNITS : RATE_UNITS;
  const rank = (v: number) => {
    let k = 0;
    while (k < labels.length - 1 && v >= 1000 ** (k + 1)) k++;
    return k;
  };
  const k = value > 0 ? rank(value) : rank(unitOf);
  // Two decimals at most, and none that are zero.
  const num = Number((value / 1000 ** k).toFixed(2));
  return `${num} ${labels[k]}`;
}

/** Local `HH:MM:SS` for a time in unix seconds, for the chart's time axis. */
export function formatClockSeconds(unixS: number): string {
  const d = new Date(unixS * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/**
 * A time-axis label for a chart that spans `spanS` seconds: the time of day
 * for up to two days, the date beyond that.
 */
export function formatAxisTime(unixS: number, spanS: number): string {
  const d = new Date(unixS * 1000);
  if (spanS > 2 * 86400) return d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** How much of the past the live chart shows, in seconds. */
export const LIVE_SPAN_S = 60;

/**
 * How far the live chart's right edge trails the newest sample, in seconds.
 * A sample arrives about once a second, so with a little more than that of
 * delay the curve always reaches the edge instead of stopping short of it.
 */
export const LIVE_DELAY_S = 1.25;

/**
 * Pairs the samples' clock with the local one so the chart's right edge can
 * move smoothly between samples. `prev` is the last offset (or null), `sampleS`
 * the newest sample's time and `nowS` the local time it arrived at, both in
 * unix seconds. The edge at local time `t` is `t + offset`. An arrival that is a
 * little early or late only nudges the offset, so the chart does not twitch.
 * A large gap (first sample, or the service was away) takes the new value as is.
 */
export function trackClock(prev: number | null, sampleS: number, nowS: number): number {
  const measured = sampleS - nowS - LIVE_DELAY_S;
  if (prev === null || Math.abs(measured - prev) > 2) return measured;
  return prev + 0.1 * (measured - prev);
}

/** The live chart's x range at local time `nowS`: a fixed span that ends at the edge. */
export function liveRange(nowS: number, offset: number | null): [number, number] {
  const hi = nowS + (offset ?? -LIVE_DELAY_S);
  return [hi - LIVE_SPAN_S, hi];
}

/**
 * The x range of a chart that follows the clock over fixed-length history:
 * `span` seconds ending `lag` seconds before `nowS`. With `lag` set to the
 * bucket length, the newest bucket's point (drawn at its start) lies just past
 * the right edge, so the line always reaches the edge and a new bucket slides
 * in from outside instead of popping up.
 */
export function followRange(nowS: number, span: number, lag: number): [number, number] {
  return [nowS - lag - span, nowS - lag];
}

/**
 * Where each point of a new series starts when it is animated in from the one
 * on show: the value it had at the same time, or its own value when it is a new
 * point. A bucket that is still filling therefore eases to its new height, and
 * a whole new range (other times) is not morphed.
 */
export function carryOver(prevT: number[], prevV: number[], nextT: number[], nextV: number[]): number[] {
  const before = new Map<number, number>();
  for (let i = 0; i < prevT.length; i++) before.set(prevT[i], prevV[i]);
  return nextT.map((t, i) => before.get(t) ?? nextV[i]);
}

/** `from` moved `p` (0 to 1) of the way to `to`. Both have the same length. */
export function blend(from: number[], to: number[], p: number): number[] {
  return to.map((v, i) => from[i] + (v - from[i]) * p);
}
