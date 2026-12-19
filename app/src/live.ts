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
