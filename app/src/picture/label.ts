// Where the names of the apps lie on the water. As on a map, a name follows the stream it is on,
// along one gentle arc. Lengths are CSS pixels. No Solid, DOM or Tauri imports, so Node can run the tests.

/** A stream, or one colour of it: its edges at each x. */
export interface Bed {
  xs: number[];
  upper: number[];
  lower: number[];
}

/** The line a name is written on: at `d` from its middle, the height is `y + slope * d + bow * d²`. */
export interface Arc {
  y: number;
  slope: number;
  bow: number;
}

export interface Spot {
  /** The middle of the name. */
  x: number;
  size: number;
}

/** Half the height of the letters against their size, with a little water around them. */
export const HALF = 0.46;
/** Steeper than this no name is written. */
const STEEP = 0.42;
/** Fewer columns say nothing of a direction. */
const LEAST_COLUMNS = 4;
/** Distance between the places that are tried. */
const TRY_PX = 14;

export const along = (arc: Arc, d: number) => arc.y + arc.slope * d + arc.bow * d * d;
export const leaning = (arc: Arc, d: number) => arc.slope + 2 * arc.bow * d;

/** The arc through the middle of a stream from one x to another, and the room it leaves above and below. */
export function arcThrough(bed: Bed, from: number, to: number): { arc: Arc; room: number } | null {
  const { xs, upper, lower } = bed;
  let start = 0;
  while (start < xs.length && xs[start] < from) start++;
  let end = start;
  while (end < xs.length && xs[end] <= to) end++;
  const n = end - start;
  if (n < LEAST_COLUMNS) return null;

  // Least squares, with the distance as a share of half the width so that the numbers stay near 1.
  const middle = (from + to) / 2;
  const half = (to - from) / 2;
  let [s1, s2, s3, s4, t0, t1, t2] = [0, 0, 0, 0, 0, 0, 0];
  for (let i = start; i < end; i++) {
    const u = (xs[i] - middle) / half;
    const y = (upper[i] + lower[i]) / 2;
    s1 += u;
    s2 += u * u;
    s3 += u ** 3;
    s4 += u ** 4;
    t0 += y;
    t1 += y * u;
    t2 += y * u * u;
  }
  const det = (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) =>
    a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
  const all = det(n, s1, s2, s1, s2, s3, s2, s3, s4);
  const arc: Arc = {
    y: det(t0, s1, s2, t1, s2, s3, t2, s3, s4) / all,
    slope: det(n, t0, s2, s1, t1, s3, s2, t2, s4) / all / half,
    bow: det(n, s1, t0, s1, s2, t1, s2, s3, t2) / all / half ** 2,
  };

  let room = Infinity;
  for (let i = start; i < end; i++) {
    const y = along(arc, xs[i] - middle);
    room = Math.min(room, y - upper[i], lower[i] - y);
  }
  return { arc, room };
}

/** Whether a name that is `width` wide can be written there. */
export function fits({ arc, room }: { arc: Arc; room: number }, width: number, size: number): boolean {
  const lean = Math.max(Math.abs(leaning(arc, -width / 2)), Math.abs(leaning(arc, width / 2)));
  return room >= size * HALF && lean <= STEEP;
}

export interface Wish {
  /** Sizes to try, largest first. */
  sizes: number[];
  widthOf: (size: number) => number;
  /** The piece of the stream that may be used. */
  from: number;
  to: number;
  /** Where the name would be best. */
  prefer: number;
}

/** The best place for a name: as large as it can be, and then level and near where it is wanted. */
export function findSpot(bed: Bed, wish: Wish): Spot | null {
  const { from, to, prefer } = wish;
  for (const size of wish.sizes) {
    const width = wish.widthOf(size);
    let best: Spot | null = null;
    let least = Infinity;
    for (let x = from + width / 2; x <= to - width / 2; x += TRY_PX) {
      const line = arcThrough(bed, x - width / 2, x + width / 2);
      if (line === null || !fits(line, width, size)) continue;
      const cost = Math.abs(line.arc.slope) * 1.5 + Math.abs(line.arc.bow) * width + Math.abs(x - prefer) / (to - from);
      if (cost < least) [best, least] = [{ x, size }, cost];
    }
    if (best) return best;
  }
  return null;
}

/** A name as it stands on the water. */
export interface Written {
  /** Its middle. */
  x: number;
  width: number;
  size: number;
  arc: Arc;
}

/** How much shows of a line near a name, 0 to 1. As on a map, lines break off where the letters are. */
export function beside(name: Written, xs: number[], ys: number[]): number {
  const half = name.width / 2;
  let clear = Infinity;
  for (let i = 0; i < xs.length; i++) {
    const d = xs[i] - name.x;
    const after = Math.abs(d) - half;
    const over = Math.abs(ys[i] - along(name.arc, Math.max(-half, Math.min(half, d)))) - name.size * HALF;
    clear = Math.min(clear, Math.max(after, over));
  }
  return Math.max(0, Math.min(1, clear / (name.size * 0.35)));
}

const LOOSE = /^[\p{Script=Latin}\p{Script=Greek}\p{Script=Cyrillic}\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\p{Script=Common}]+$/u;

/** The letters of a name, or `null` when the script joins them, so that they must stay together. */
export function lettersOf(name: string): string[] | null {
  return LOOSE.test(name) ? [...new Intl.Segmenter().segment(name)].map((s) => s.segment) : null;
}
