// Pure helpers for what is going on right now. No Solid or Tauri imports, so
// Node's type stripping can run the tests without a bundler.
import { type RateUnit } from "./format.ts";
import type { AppStat, Rate } from "./types";

/** What an axis counts: a speed in one of its units, or an amount in bytes. */
export type Measure = RateUnit | "amount";

/** How many of the axis's units are in a byte. */
export const perByte = (unit: Measure) => (unit === "bits" ? 8 : 1);

/** The speed of all of them together. */
export function sumRates(apps: AppStat[]): Rate {
  const sum = { up_bps: 0, down_bps: 0 };
  for (const { rate } of apps) {
    sum.up_bps += rate.up_bps;
    sum.down_bps += rate.down_bps;
  }
  return sum;
}

/** "across 6 apps", "across 1 app". */
export function appsLine(n: number): string {
  return `across ${n} ${n === 1 ? "app" : "apps"}`;
}

/** The first `n` apps; the snapshot is already busiest-first. */
export function topApps(apps: AppStat[], n: number): AppStat[] {
  return apps.slice(0, n);
}

/**
 * `latest` in the order of `shown`, newcomers last. A row that left the list
 * stays with no speed. Used while the user points at the rows, so the row
 * under the pointer stays the same app.
 */
export function holdOrder(shown: AppStat[], latest: AppStat[]): AppStat[] {
  const left = new Map(latest.map((a) => [a.app, a]));
  const rows = shown.map((a) => {
    const now = left.get(a.app);
    left.delete(a.app);
    return now ?? { ...a, rate: { up_bps: 0, down_bps: 0 } };
  });
  return [...rows, ...left.values()];
}

/** First letter or digit of a name, upper-cased; "?" when it has none. */
export function avatarLetter(name: string): string {
  const m = name.match(/[\p{L}\p{N}]/u);
  return m ? m[0].toUpperCase() : "?";
}

const NICE = [1, 2, 2.5, 5];

/**
 * The chart's y axis for a peak in the display unit (bits per second, or bytes
 * per second when `unit` is bytes): the smallest nice step
 * (1, 2, 2.5 or 5 times a power of ten) that puts the peak plus 5% headroom
 * within 5 steps, and the top, a whole number of steps up. Without traffic it
 * is 8 Kbps (1 KB/s), so an idle chart still has a scale.
 */
export function yScale(max: number, unit: Measure = "bits"): { top: number; step: number } {
  if (!(max > 0)) return unit === "bits" ? { top: 8000, step: 2000 } : { top: 1000, step: 250 };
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
const AMOUNT_UNITS = ["B", "KB", "MB", "GB", "TB"];

/**
 * A y-axis tick, given in the display unit, in the prefix that suits its own
 * size ("250 Kbps", "1.25 MB/s"). Zero has no size of its own, so it takes
 * the prefix of the axis top, `unitOf` ("0 Mbps").
 */
export function axisRate(value: number, unitOf: number, unit: Measure = "bits"): string {
  const labels = { bits: RATE_UNITS, bytes: BYTE_UNITS, amount: AMOUNT_UNITS }[unit];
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

/** What the y axis keeps between frames: the scale on show, and when a lower one was first wanted (if it is). */
export interface AxisHold {
  scale: { top: number; step: number };
  since: number | null;
}

/** How long a lower scale has to be wanted without a break before the axis steps down to it, in milliseconds. */
export const SHRINK_AFTER_MS = 4000;

/**
 * The y scale to show for a peak, steadied so the axis does not twitch. A higher
 * scale is taken at once, since the data would not fit. A lower one is taken only
 * when it has been wanted for `SHRINK_AFTER_MS` without a break, so a peak that
 * comes and goes does not make the axis go up and down. Never below the idle
 * scale, so a trickle of traffic does not keep rescaling. `prev` is null the
 * first time.
 */
export function holdScale(prev: AxisHold | null, peak: number, unit: Measure, nowMs: number): AxisHold {
  const idle = yScale(0, unit);
  const fit = yScale(peak, unit);
  const wanted = fit.top < idle.top ? idle : fit;
  if (prev === null || wanted.top > prev.scale.top) return { scale: wanted, since: null };
  if (wanted.top === prev.scale.top) return { scale: prev.scale, since: null };
  const since = prev.since ?? nowMs;
  return nowMs - since >= SHRINK_AFTER_MS ? { scale: wanted, since: null } : { scale: prev.scale, since };
}

/** How quickly the axis top closes on its scale, in milliseconds (see `VALUE_TAU_MS`). */
export const AXIS_TAU_MS = 160;

/** The axis top `shown` moved towards `target` over `dtMs`; it is `target` outright the first time (null) and once close. */
export function easeTop(shown: number | null, target: number, dtMs: number): number {
  if (shown === null) return target;
  const next = shown + (target - shown) * (1 - Math.exp(-Math.max(0, dtMs) / AXIS_TAU_MS));
  return Math.abs(target - next) <= target * 0.002 ? target : next;
}
