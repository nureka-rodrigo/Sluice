// Pure helpers for the time scrubber under the Traffic graph. No Solid, Tauri
// or uPlot imports, so Node's type stripping can run the tests without a bundler.

/**
 * The part of the range the user picked. `to` is null while the window runs
 * up to now, so it keeps following live traffic instead of ending at the
 * moment it was picked.
 */
export interface Selection {
  from: number;
  to: number | null;
}

const BUCKET_STEPS = [60, 300, 900, 1_800, 3_600, 7_200, 21_600, 86_400];
const TARGET_BUCKETS = 180;

/** The bucket to ask for over a window of `span` seconds: the shortest natural step that gives at most 180 buckets. */
export function windowBucket(span: number): number {
  return BUCKET_STEPS.find((s) => span / s <= TARGET_BUCKETS) ?? 86_400;
}

/** `t` moved to the nearest bucket edge, counting edges from `lo` so they line up with the overview's buckets. */
export function snapTime(t: number, lo: number, bucket: number): number {
  return lo + Math.round((t - lo) / bucket) * bucket;
}

/** Where `t` falls in `[lo, hi]`, from 0 to 1. */
export function fraction(t: number, lo: number, hi: number): number {
  return hi > lo ? Math.min(1, Math.max(0, (t - lo) / (hi - lo))) : 0;
}

/** The time at `f` (0 to 1) of `[lo, hi]`. */
export function timeAt(f: number, lo: number, hi: number): number {
  return lo + Math.min(1, Math.max(0, f)) * (hi - lo);
}

export interface Pair {
  from: number;
  to: number;
}

/** The smallest window the scrubber allows: two buckets of the overview. */
export const minSpan = (bucket: number) => 2 * bucket;

/**
 * Move one handle to `t` (snapped to a bucket edge), keeping both inside
 * `[lo, hi]` and at least two buckets apart.
 */
export function moveHandle(cur: Pair, which: "from" | "to", t: number, lo: number, hi: number, bucket: number): Pair {
  const at = snapTime(t, lo, bucket);
  const gap = minSpan(bucket);
  if (which === "from") return { from: Math.max(lo, Math.min(at, cur.to - gap)), to: cur.to };
  return { from: cur.from, to: Math.min(hi, Math.max(at, cur.from + gap)) };
}

/**
 * Slide a whole window by `delta` seconds, snapped to bucket edges, keeping
 * its length. It stops at either edge of the overview instead of shrinking.
 */
export function moveWindow(start: Pair, delta: number, lo: number, hi: number, bucket: number): Pair {
  const span = start.to - start.from;
  const shift = Math.round(delta / bucket) * bucket;
  const from = Math.max(lo, Math.min(start.from + shift, hi - span));
  return { from, to: from + span };
}

/** The handles as times in the overview: an open end sits at `hi`, a start before `lo` is held at `lo`. */
export function pairOf(sel: Selection | null, lo: number, hi: number): Pair {
  if (sel === null) return { from: lo, to: hi };
  return { from: Math.max(lo, sel.from), to: sel.to === null ? hi : Math.min(hi, sel.to) };
}

/**
 * The selection for a pair of handles. A window that covers everything is no
 * selection at all, and one that reaches the right edge keeps following now.
 */
export function selectionOf(pair: Pair, lo: number, hi: number, bucket: number): Selection | null {
  const open = pair.to >= hi - bucket / 2;
  if (open && pair.from <= lo) return null;
  return { from: pair.from, to: open ? null : pair.to };
}

/**
 * The part around a click at `t` on the graph: the nearest point's bucket and
 * one on each side, or that day alone. A bucket is plotted at its start. The
 * part is closed, so it stays on the moment picked. `null` when it is the whole
 * overview, or `t` is outside it. Nothing finer than a minute is kept.
 */
export function spikeSelection(t: number, bucket: number, lo: number, hi: number): Selection | null {
  if (t < lo || t >= hi) return null;
  const b = Math.max(bucket, 60);
  const nearest = Math.min(Math.round((t - lo) / b), Math.ceil((hi - lo) / b) - 1);
  const at = lo + nearest * b;
  const around = b >= 86_400 ? 0 : b;
  const from = Math.max(lo, at - around);
  const to = Math.min(hi, at + b + around);
  return from <= lo && to >= hi ? null : { from, to };
}

/**
 * True when some of the selection is still inside the overview (the overview
 * moves on as time passes). A part picked by a click can be narrower than the
 * scrubber's handles go.
 */
export function visible(sel: Selection | null, lo: number): boolean {
  return sel !== null && (sel.to === null || sel.to - Math.max(lo, sel.from) >= 60);
}

/**
 * A closed SVG path for an area chart of `values` over a `w` x `h` box, scaled
 * to the largest value. The top edge is a smooth curve through the points
 * (a monotone cubic, so it never rises above or dips below the points it
 * joins) and runs flat out to both sides.
 */
export function areaPath(values: number[], w: number, h: number): string {
  const n = values.length;
  if (n === 0) return "";
  const max = Math.max(...values, 1);
  const step = w / n;
  const xs = values.map((_, i) => (i + 0.5) * step);
  const ys = values.map((v) => h - (v / max) * (h - 2));
  const f = (v: number) => v.toFixed(1);

  // Slopes at the points: zero at a peak or a dip, else the harmonic mean of the slopes either side.
  const d = values.slice(1).map((_, i) => (ys[i + 1] - ys[i]) / step);
  const m = values.map((_, i) => {
    if (i === 0) return d[0] ?? 0;
    if (i === n - 1) return d[n - 2];
    return d[i - 1] * d[i] <= 0 ? 0 : (2 * d[i - 1] * d[i]) / (d[i - 1] + d[i]);
  });

  let path = `M0,${f(h)} L0,${f(ys[0])} L${f(xs[0])},${f(ys[0])}`;
  for (let i = 0; i < n - 1; i++) {
    const third = step / 3;
    path += ` C${f(xs[i] + third)},${f(ys[i] + m[i] * third)} ${f(xs[i + 1] - third)},${f(ys[i + 1] - m[i + 1] * third)} ${f(xs[i + 1])},${f(ys[i + 1])}`;
  }
  return `${path} L${f(w)},${f(ys[n - 1])} L${f(w)},${f(h)} Z`;
}
