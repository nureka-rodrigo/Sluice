// Pure helpers for the Live screen. No Solid, Tauri or uPlot imports, so
// Node's type stripping can run the tests without a bundler.
import { formatClock, formatRate } from "./format.ts";
import type { AppStat, Peak } from "./types";

/** The footnote under a rate card: the day's peak and when it happened. `p.bps` is bytes per second. */
export function peakLine(p: Peak): string {
  if (p.bps === 0) return "No traffic yet today";
  return `Peak today ${formatRate(p.bps)} · ${formatClock(p.unix_ms)}`;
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

/** The smallest "nice" number (1, 2, 2.5, 5 or 10 times a power of ten) that is at least `v`, so the axis tops out on a grid line. */
export function niceCeil(v: number): number {
  if (!(v > 0)) return 1;
  const pow = 10 ** Math.floor(Math.log10(v));
  for (const m of [1, 2, 2.5, 5, 10]) {
    if (m * pow >= v) return m * pow;
  }
  return 10 * pow;
}

/** Local `HH:MM:SS` for a time in unix seconds, for the chart's time axis. */
export function formatClockSeconds(unixS: number): string {
  const d = new Date(unixS * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}
