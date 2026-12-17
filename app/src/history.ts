// Per-app speed history for the sparklines. Type-only imports, so Node's
// type stripping can run the tests without a bundler.
import type { Snapshot } from "./types";

/** Samples kept per app: one a second for the last minute. */
export const HISTORY_LEN = 60;

/**
 * Append each app's combined speed (up + down) to its history, keeping the
 * last `HISTORY_LEN` samples. Apps missing from `snap` are dropped. Returns a
 * new map; `hist` and its arrays are not changed.
 */
export function pushSnapshot(hist: Map<string, number[]>, snap: Snapshot): Map<string, number[]> {
  const next = new Map<string, number[]>();
  for (const a of snap.apps) {
    const prev = hist.get(a.app) ?? [];
    const samples = [...prev, a.rate.up_bps + a.rate.down_bps];
    next.set(a.app, samples.length > HISTORY_LEN ? samples.slice(-HISTORY_LEN) : samples);
  }
  return next;
}

/**
 * An SVG `points` string for `samples` in a `width` x `height` box. The last
 * sample sits at x = `width`; y is scaled to the largest sample, and an
 * all-zero history lies flat along the bottom (y = `height`).
 */
export function sparklinePoints(samples: number[], width: number, height: number): string {
  if (samples.length === 0) return "";
  const max = Math.max(...samples);
  const step = samples.length > 1 ? width / (samples.length - 1) : 0;
  const x0 = samples.length > 1 ? 0 : width;
  return samples
    .map((v, i) => {
      const x = round(x0 + i * step);
      const y = round(max > 0 ? height - (v / max) * height : height);
      return `${x},${y}`;
    })
    .join(" ");
}

function round(n: number): number {
  return Math.round(n * 100) / 100;
}
