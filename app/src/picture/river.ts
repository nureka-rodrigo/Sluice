// The river's geometry: streams on top of each other, and their way through the gates.
// Lengths are CSS pixels. No Solid, DOM or Tauri imports, so Node can run the tests.

/** Bytes per second. */
export interface Flow {
  down: number;
  up: number;
}

/** A stream at one moment. Upload is from `top` to `mid`, download from `mid` to `low`. */
export interface Band {
  top: number;
  mid: number;
  low: number;
}

/** The least thickness of a stream that is alive. */
export const THREAD = 1.2;
/** From this thickness on, a stream keeps the whole gap to the next. */
const WHOLE_GAP_FROM = 3;

/** Pixels per byte a second, so that the busiest moment fills the bed. `floor` keeps chatter small. */
export function fitScale(peak: number, height: number, floor: number): number {
  return height / Math.max(peak, floor);
}

/** Lays the streams of one moment below each other. `topFor` says where they start, given their height. */
export function stack(flows: Flow[], scale: number, topFor: (height: number) => number, gap: number): Band[] {
  const parts = flows.map(({ down, up }) => {
    const h = (down + up) * scale;
    const k = h > 0 && h < THREAD ? THREAD / h : 1;
    return { up: up * scale * k, all: h * k, gap: gap * Math.min(1, (h * k) / WHOLE_GAP_FROM) };
  });
  const last = parts.findLastIndex((p) => p.all > 0);
  // A gap belongs between two streams, so not below the last.
  const height = parts.reduce((sum, p, i) => sum + p.all + (i < last ? p.gap : 0), 0);
  let y = topFor(height);
  return parts.map((p, i) => {
    const band = { top: y, mid: y + p.up, low: y + p.all };
    y += p.all + (i < last ? p.gap : 0);
    return band;
  });
}

/** How much of the room that is left shows above the river. The rest is below it. */
const LEAN = 0.12;

/**
 * Where the surface of a river of this height is. It lies high in its bed: the busiest streams have
 * the upper gates, and water that ran up to its gate would look wrong.
 */
export function surface(height: number, bed: { top: number; depth: number }): number {
  return bed.top + (bed.depth - height) * LEAN;
}

/**
 * The heights of a line that keeps to the general direction, as the mean of `reach` columns on both
 * sides. Near an end it is fewer, so that the line starts and ends where the stream does.
 */
export function calm(heights: number[], reach: number): number[] {
  const sums = [0];
  for (const y of heights) sums.push(sums[sums.length - 1] + y);
  const last = heights.length - 1;
  return heights.map((_, i) => {
    const r = Math.min(reach, i, last - i);
    return (sums[i + r + 1] - sums[i - r]) / (2 * r + 1);
  });
}

/** A gate in the wall. */
export interface Opening {
  /** The middle of the opening. */
  y: number;
  /** Its height with the plate up. */
  open: number;
  /** How far the plate is down, 0 to 1. */
  shut: number;
}

/** The stream where it passes the wall, or `null` when nothing does. */
export function through(band: Band, gate: Opening): Band | null {
  const before = band.low - band.top;
  const room = gate.open * (1 - gate.shut);
  const h = Math.min(before, room - 2);
  if (h <= 0) return null;
  // The plate comes from above, so what is left open is the lower part.
  const top = gate.y + gate.open / 2 - room / 2 - h / 2;
  return { top, mid: top + ((band.mid - band.top) / before) * h, low: top + h };
}

/** The way out of the picture may bulge no more than this, in pixels. */
const BULGE = 60;
/** What must be left of a stream that gets thinner as it leaves. */
const LEFT = 0.4;

/**
 * How a stream goes on after its last column: the slope of its edges, and for how far they may keep
 * it. `before` is the band `dx` earlier. Without this the river has a corner where the picture ends.
 */
export function leave(band: Band, before: Band, dx: number, most: number): { reach: number; slope: Band } {
  const slope = {
    top: (band.top - before.top) / dx,
    mid: (band.mid - before.mid) / dx,
    low: (band.low - before.low) / dx,
  };
  const thick = band.low - band.top;
  const steepest = Math.max(Math.abs(slope.top), Math.abs(slope.low));
  const narrowing = slope.top - slope.low;
  let reach = thick > 0 ? most : 0;
  if (steepest > 0) reach = Math.min(reach, BULGE / steepest);
  if (narrowing > 0) reach = Math.min(reach, ((1 - LEFT) * thick) / narrowing);
  return { reach, slope };
}

/** How much of the way from the picture to the wall a turn takes at each end. */
export const BEND = 0.45;
/** Columns in a turn. */
const TURN = 20;

/** The way from the last column of the picture to the gate, as further columns. */
export function turn(
  from: { x: number; band: Band },
  way: { reach: number; slope: Band },
  to: { x: number; band: Band },
): { xs: number[]; bands: Band[] } {
  const bend = (to.x - from.x) * BEND;
  const xs: number[] = [];
  const bands: Band[] = [];
  for (let i = 1; i <= TURN; i++) {
    const t = i / TURN;
    const s = 1 - t;
    const curve = (a: number, b: number, c: number, d: number) => s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c + t * t * t * d;
    const edge = (k: keyof Band) => curve(from.band[k], from.band[k] + way.slope[k] * way.reach, to.band[k], to.band[k]);
    xs.push(curve(from.x, from.x + way.reach, to.x - bend, to.x));
    bands.push({ top: edge("top"), mid: edge("mid"), low: edge("low") });
  }
  return { xs, bands };
}
