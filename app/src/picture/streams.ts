// Each app's traffic over the last minutes, one value a second: what every picture is drawn from.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { plainName } from "../names.ts";
import type { RecentRates, Snapshot } from "../types";

export interface Stream {
  app: string;
  name: string;
  /** Bytes per second at each time of `Water.at`. */
  up: number[];
  down: number[];
}

export interface Water {
  /** Unix seconds, oldest first. */
  at: number[];
  /** Apps with traffic in that time. */
  streams: Stream[];
}

/** Seconds kept, as many as the service does. */
export const KEPT = 360;
/** Longer without an answer is time nobody knows about. */
const GAP_S = 3;

export const DRY: Water = { at: [], streams: [] };

const zeros = (n: number) => new Array<number>(n).fill(0);

/** `a` and then `b`, dry in between when time is missing, and no longer than `KEPT`. */
function join(a: Water, b: Water): Water {
  const end = a.at[a.at.length - 1];
  const dry = a.at.length > 0 && b.at[0] - end > GAP_S ? [end + 1, b.at[0] - 1] : [];
  const at = [...a.at, ...dry, ...b.at];
  const cut = Math.max(0, at.length - KEPT);
  const before = new Map(a.streams.map((s) => [s.app, s]));
  const after = new Map(b.streams.map((s) => [s.app, s]));
  const streams: Stream[] = [];
  for (const app of new Set([...before.keys(), ...after.keys()])) {
    const [x, y] = [before.get(app), after.get(app)];
    const row = (pick: (s: Stream) => number[]) =>
      [...(x ? pick(x) : zeros(a.at.length)), ...zeros(dry.length), ...(y ? pick(y) : zeros(b.at.length))].slice(cut);
    const [up, down] = [row((s) => s.up), row((s) => s.down)];
    if (up.some((v) => v > 0) || down.some((v) => v > 0)) streams.push({ app, name: (y ?? x)!.name, up, down });
  }
  return { at: at.slice(cut), streams };
}

/** The seconds in a row for which `keep` holds. */
function part(water: Water, keep: (t: number) => boolean): Water {
  const from = water.at.findIndex(keep);
  if (from < 0) return DRY;
  const to = water.at.findLastIndex(keep) + 1;
  const streams = water.streams.map((s) => ({ ...s, up: s.up.slice(from, to), down: s.down.slice(from, to) }));
  return { at: water.at.slice(from, to), streams };
}

/** One more second. */
export function pour(water: Water, snap: Snapshot): Water {
  const t = snap.unix_ms / 1000;
  const newest = water.at[water.at.length - 1] ?? -Infinity;
  if (t === newest) return water;
  // The clock was set back. What came after this moment is out of order now.
  const known = t < newest ? part(water, (at) => at < t) : water;
  const streams = snap.apps.map((a) => ({ app: a.app, name: a.name, up: [a.rate.up_bps], down: [a.rate.down_bps] }));
  return join(known, { at: [t], streams });
}

/** Puts in the minutes the service kept, so a window that just opened does not start dry. */
export function fill(water: Water, rates: RecentRates): Water {
  if (rates.at.length === 0) return water;
  const known: Water = { at: rates.at.map((ms) => ms / 1000), streams: rates.apps };
  const [first, last] = [known.at[0], known.at[known.at.length - 1]];
  const [older, newer] = [part(water, (t) => t < first), part(water, (t) => t > last)];
  const joined = join(older, known);
  return newer.at.length > 0 ? join(joined, newer) : joined;
}

/**
 * Reads `values` at any time. Runs smoothly from one second to the next and never past either
 * (a cubic with harmonic-mean slopes). Nothing before the first. The last one holds for `holds`
 * seconds, after which an answer is overdue. Fastest when asked for times in order.
 */
export function reader(at: number[], values: number[], holds = GAP_S): (t: number) => number {
  const n = at.length;
  const slope = (k: number) => (values[k + 1] - values[k]) / (at[k + 1] - at[k]);
  const tangent = (k: number) => {
    if (k === 0 || k === n - 1) return 0;
    const [a, b] = [slope(k - 1), slope(k)];
    return a * b <= 0 ? 0 : (2 * a * b) / (a + b);
  };
  let i = 0;
  return (t) => {
    if (n === 0 || t < at[0]) return 0;
    if (t >= at[n - 1]) return t > at[n - 1] + holds ? 0 : values[n - 1];
    while (at[i] > t) i--;
    while (at[i + 1] <= t) i++;
    const [a, b] = [values[i], values[i + 1]];
    if (a === b) return a;
    const h = at[i + 1] - at[i];
    const x = (t - at[i]) / h;
    const y = 1 - x;
    const v = a + (b - a) * x * x * (3 - 2 * x) + h * x * y * (tangent(i) * y - tangent(i + 1) * x);
    return Math.min(Math.max(a, b), Math.max(Math.min(a, b), v));
  };
}

/**
 * The same for water: a line from second to second whose corners are rounded off, all the way to the
 * middle of the next. A burst of one second is a quarter lower on it and a little longer, with as
 * much in it.
 */
export function flowing(at: number[], values: number[], holds = GAP_S): (t: number) => number {
  const n = at.length;
  const straight = (k: number, t: number) => values[k] + ((values[k + 1] - values[k]) * (t - at[k])) / (at[k + 1] - at[k]);
  let i = 0;
  return (t) => {
    if (n === 0 || t < at[0] || t > at[n - 1] + holds) return 0;
    if (n === 1) return values[0];
    while (at[i] > t) i--;
    while (i < n - 1 && at[i + 1] <= t) i++;
    // The nearest corner, and how far it is rounded off. After a gap in time that is not into the gap.
    const k = i < n - 1 && at[i + 1] - t < t - at[i] ? i + 1 : i;
    const [before, after] = [k > 0 ? at[k] - at[k - 1] : Infinity, k < n - 1 ? at[k + 1] - at[k] : Infinity];
    const r = Math.min(before, after) / 2;
    const x = t - at[k];
    if (Math.abs(x) >= r) return i < n - 1 ? straight(i, t) : values[i];
    const a = k > 0 ? straight(k - 1, at[k] - r) : values[k];
    const b = k < n - 1 ? straight(k, at[k] + r) : values[k];
    const s = (x + r) / (2 * r);
    return a * (1 - s) * (1 - s) + 2 * values[k] * s * (1 - s) + b * s * s;
  };
}

/** Bytes a stream moved since `from`, both ways. */
export function moved(at: number[], stream: Stream, from: number): number {
  let sum = 0;
  for (let i = at.length - 1; i >= 0 && at[i] > from; i--) sum += stream.up[i] + stream.down[i];
  return sum;
}

export interface Moment {
  /** The second it was measured, in unix seconds. */
  at: number;
  /** All apps together, in bytes per second. */
  down: number;
  up: number;
  /** Those with traffic then, busiest first. */
  apps: { app: string; name: string; down: number; up: number }[];
}

/** What was measured nearest to a time, or `null` when nothing was within `near` seconds of it. */
export function moment(water: Water, t: number, near = GAP_S / 2): Moment | null {
  let i = water.at.findIndex((at) => at >= t);
  if (i < 0) i = water.at.length - 1;
  if (i > 0 && t - water.at[i - 1] < water.at[i] - t) i--;
  if (i < 0 || Math.abs(water.at[i] - t) > near) return null;
  const apps = water.streams
    .map((s) => ({ app: s.app, name: plainName(s.app, s.name), down: s.down[i], up: s.up[i] }))
    .filter((a) => a.down + a.up > 0)
    .sort((a, b) => b.down + b.up - (a.down + a.up));
  const sum = (pick: (a: (typeof apps)[number]) => number) => apps.reduce((n, a) => n + pick(a), 0);
  return { at: water.at[i], down: sum((a) => a.down), up: sum((a) => a.up), apps };
}
