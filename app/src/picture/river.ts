// The river's geometry: streams on top of each other, and their way through the gates.
// Lengths are CSS pixels. No Solid, DOM or Tauri imports, so Node can run the tests.

/** Bytes per second. */
export interface Flow {
  down: number;
  up: number;
  /** How far it has begun, 0 to 1, while it comes or goes. */
  there?: number;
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
  const parts = flows.map(({ down, up, there = 1 }) => {
    const h = (down + up) * scale;
    const all = h > 0 ? Math.max(h, THREAD * there) : 0;
    return { up: h > 0 ? (up * scale * all) / h : 0, all, gap: 0 };
  });
  // A gap belongs between two streams, so it opens as far as there is something below it.
  let [below, height] = [0, 0];
  for (let i = parts.length - 1; i >= 0; i--) {
    const p = parts[i];
    p.gap = gap * Math.min(1, p.all / WHOLE_GAP_FROM) * Math.min(1, below / THREAD);
    below += p.all;
    height += p.all + p.gap;
  }
  let y = topFor(height);
  return parts.map((p) => {
    const band = { top: y, mid: y + p.up, low: y + p.all };
    y += p.all + p.gap;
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
 * The heights of a line that keeps to the general direction, as the mean over `reach` pixels to both
 * sides. Near an end it is over fewer, so that the line starts and ends where the stream does.
 */
export function calm(xs: number[], ys: number[], reach: number): number[] {
  const last = xs.length - 1;
  // What is between the line and zero, from its start to each column.
  const sums = [0];
  for (let i = 1; i <= last; i++) sums.push(sums[i - 1] + ((ys[i - 1] + ys[i]) / 2) * (xs[i] - xs[i - 1]));
  /** The same up to any place, `i` being the column before it. */
  const upTo = (x: number, i: number) => {
    const dx = x - xs[i];
    return sums[i] + dx * (ys[i] + ((ys[i + 1] - ys[i]) * dx) / (xs[i + 1] - xs[i]) / 2);
  };
  let [a, b] = [0, 0];
  return xs.map((x, i) => {
    const r = Math.min(reach, x - xs[0], xs[last] - x);
    if (r <= 0) return ys[i];
    while (xs[a + 1] < x - r) a++;
    while (xs[b + 1] < x + r) b++;
    return (upTo(x + r, b) - upTo(x - r, a)) / (2 * r);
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
/** What is left at the least of a stream that gets thinner as it leaves. */
const LEFT = 0.4;

/**
 * How the streams go on after their last column, or the river has a corner where the picture ends:
 * for how far they keep their direction, and where that leads. It is as far for all of them, as two
 * that turned at different places could run into each other. `before` is where they were `dx` earlier.
 */
export function leave(bands: Band[], before: Band[], dx: number, most: number): { reach: number; bands: Band[] } {
  let steepest = 0;
  bands.forEach((b, i) => {
    steepest = Math.max(steepest, Math.abs(b.top - before[i].top) / dx, Math.abs(b.low - before[i].low) / dx);
  });
  const reach = steepest > 0 ? Math.min(most, BULGE / steepest) : most;
  const on = (now: number, then: number) => now + ((now - then) / dx) * reach;
  // One that would be used up before it turns keeps some water, and the ones below it make room.
  let moved = 0;
  return {
    reach,
    bands: bands.map((b, i) => {
      const top = on(b.top, before[i].top) + moved;
      const low = on(b.low, before[i].low) + moved;
      const thick = Math.max(low - top, LEFT * (b.low - b.top));
      moved += thick - (low - top);
      const mid = Math.max(0, Math.min(thick, on(b.mid, before[i].mid) - on(b.top, before[i].top)));
      return { top, mid: top + mid, low: top + thick };
    }),
  };
}

/** How much of the way from the picture to the wall a turn takes at each end. */
export const BEND = 0.45;
/** Columns in a turn. */
const TURN = 40;

/** The way from the last column of the picture to the gate, as further columns. It sets out towards `way`. */
export function turn(
  from: { x: number; band: Band },
  way: { x: number; band: Band },
  to: { x: number; band: Band },
): { xs: number[]; bands: Band[] } {
  const bend = (to.x - from.x) * BEND;
  const xs: number[] = [];
  const bands: Band[] = [];
  for (let i = 1; i <= TURN; i++) {
    const t = i / TURN;
    const s = 1 - t;
    const curve = (a: number, b: number, c: number, d: number) => s * s * s * a + 3 * s * s * t * b + 3 * s * t * t * c + t * t * t * d;
    const edge = (k: keyof Band) => curve(from.band[k], way.band[k], to.band[k], to.band[k]);
    xs.push(curve(from.x, way.x, to.x - bend, to.x));
    bands.push({ top: edge("top"), mid: edge("mid"), low: edge("low") });
  }
  return { xs, bands };
}
