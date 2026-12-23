// Shapes as triangles for the graphics card: the area between two lines, and thin lines. The card
// does not smooth edges, so each shape gets a soft rim of its own. Lengths are CSS pixels.
// No Solid, DOM or Tauri imports, so Node can run the tests.

/** Bytes of a vertex: x and y as floats, then red, green, blue and alpha, the alpha worked into the colour. */
export const STRIDE = 12;

export interface Strips {
  /** Starts again. `rim` is how far an edge is soft to each side: half a pixel of the screen. */
  start: (rim: number) => void;
  /** The area between two lines over the same columns. */
  add: (xs: number[], upper: number[], lower: number[], colour: string, alpha: number) => void;
  /** Everything since the start, to be drawn as one triangle strip. */
  data: () => Uint8Array<ArrayBuffer>;
}

/** How much longer something is straight down than square to a line, at one of its points. */
function stretch(xs: number[], ys: number[], i: number): number {
  const a = i > 0 ? i - 1 : 0;
  const b = i < xs.length - 1 ? i + 1 : i;
  const dx = xs[b] - xs[a];
  if (dx <= 0) return 1;
  const slope = (ys[b] - ys[a]) / dx;
  return Math.sqrt(1 + slope * slope);
}

// This runs for some hundred shapes in every frame, so it keeps its arrays and makes no others.
export function createStrips(): Strips {
  let raw = new ArrayBuffer(STRIDE * 8192);
  let places = new Float32Array(raw);
  let inks = new Uint32Array(raw);
  /** In use, in numbers of four bytes. */
  let used = 0;
  let rim = 0.5;
  // The shape at hand: each edge from outside to inside, and the colour between.
  let columns = 0;
  let [above, top, low, below] = [0, 0, 0, 0].map(() => new Float64Array(0));
  let tint = new Uint32Array(0);
  let parsed = "";
  let [r, g, b] = [0, 0, 0];

  function makeRoom(vertices: number) {
    const bytes = used * 4 + vertices * STRIDE;
    if (bytes <= raw.byteLength) return;
    const more = new ArrayBuffer(Math.max(bytes, raw.byteLength * 2));
    new Uint8Array(more).set(new Uint8Array(raw, 0, used * 4));
    raw = more;
    places = new Float32Array(raw);
    inks = new Uint32Array(raw);
  }

  function put(x: number, y: number, ink: number) {
    places[used] = x;
    places[used + 1] = y;
    inks[used + 2] = ink;
    used += 3;
  }

  const ink = (a: number) =>
    ((Math.round(255 * a) << 24) | (Math.round(b * a) << 16) | (Math.round(g * a) << 8) | Math.round(r * a)) >>> 0;

  /** One row of triangles. An edge without a colour is where the shape has faded to nothing. */
  function row(xs: number[], ups: Float64Array, lows: Float64Array, upInks: Uint32Array | null, lowInks: Uint32Array | null) {
    const last = xs.length - 1;
    // The first and the last corner come twice, so that shapes do not hang together.
    put(xs[0], ups[0], upInks === null ? 0 : upInks[0]);
    for (let i = 0; i <= last; i++) {
      put(xs[i], ups[i], upInks === null ? 0 : upInks[i]);
      put(xs[i], lows[i], lowInks === null ? 0 : lowInks[i]);
    }
    put(xs[last], lows[last], lowInks === null ? 0 : lowInks[last]);
  }

  return {
    start(next) {
      used = 0;
      rim = next;
    },
    add(xs, upper, lower, colour, alpha) {
      const n = xs.length;
      if (n < 2) return;
      if (colour !== parsed) {
        parsed = colour;
        const rgb = parseInt(colour.slice(1), 16);
        [r, g, b] = [rgb >> 16, (rgb >> 8) & 255, rgb & 255];
      }
      if (n > columns) {
        columns = n * 2;
        [above, top, low, below] = [0, 0, 0, 0].map(() => new Float64Array(columns));
        tint = new Uint32Array(columns);
      }
      const whole = ink(alpha);
      for (let i = 0; i < n; i++) {
        const y0 = upper[i];
        const y1 = lower[i];
        const thick = Math.max(0, y1 - y0);
        const up = rim * stretch(xs, upper, i);
        const down = rim * stretch(xs, lower, i);
        // What is thinner than its two rims is fainter instead.
        const fits = thick >= up + down;
        above[i] = y0 - up;
        top[i] = y0 + (fits ? up : (thick * up) / (up + down));
        low[i] = fits ? y1 - down : top[i];
        below[i] = y1 + down;
        tint[i] = fits ? whole : ink((alpha * 2 * thick) / (thick + up + down));
      }
      makeRoom(n * 6 + 6);
      row(xs, above, top, null, tint);
      row(xs, top, low, tint, tint);
      row(xs, low, below, tint, null);
    },
    data: () => new Uint8Array(raw, 0, used * 4),
  };
}

// The lines on the water are worked out some hundred times in every frame as well. What the functions
// below come to goes into the arrays that they are given.

/** How far a line on the water is from the nearer bank at each column, straight across to it. Less than nothing is on land. */
export function berth(xs: number[], ys: number[], upper: number[], lower: number[], into: number[] = []): number[] {
  into.length = ys.length;
  for (let i = 0; i < ys.length; i++) {
    into[i] = Math.min((ys[i] - upper[i]) / stretch(xs, upper, i), (lower[i] - ys[i]) / stretch(xs, lower, i));
  }
  return into;
}

export interface Dash {
  xs: number[];
  ys: number[];
  /** The least room along it. */
  room: number;
}

/** Straight pieces in a dash. */
const PIECES = 8;

/**
 * Calls `each` with the dashes of a line, `on` pixels long and `off` pixels apart. A growing `shift`
 * moves them to the right. `room` is how much of it there is at each column. It is the same dash every
 * time, with other numbers.
 */
export function dashes(
  xs: number[],
  ys: number[],
  room: number[],
  { on, off, shift }: { on: number; off: number; shift: number },
  each: (dash: Dash) => void,
): void {
  const every = on + off;
  const [first, last] = [xs[0], xs[xs.length - 1]];
  let i = 1;
  const dash: Dash = { xs: [], ys: [], room: Infinity };
  for (let from = first + (((shift % every) + every) % every) - every; from < last; from += every) {
    const a = Math.max(first, from);
    const b = Math.min(last, from + on);
    if (b <= a) continue;
    dash.room = Infinity;
    for (let k = 0; k <= PIECES; k++) {
      const x = a + ((b - a) * k) / PIECES;
      while (i < xs.length - 1 && xs[i] < x) i++;
      const t = (x - xs[i - 1]) / (xs[i] - xs[i - 1] || 1);
      dash.xs[k] = x;
      dash.ys[k] = ys[i - 1] + (ys[i] - ys[i - 1]) * t;
      dash.room = Math.min(dash.room, room[i - 1] + (room[i] - room[i - 1]) * t);
    }
    each(dash);
  }
}

export interface Ribbon {
  upper: number[];
  lower: number[];
}

/** The two edges of a line of this width. */
export function ribbon(xs: number[], ys: number[], width: number, into: Ribbon = { upper: [], lower: [] }): Ribbon {
  into.upper.length = into.lower.length = xs.length;
  for (let i = 0; i < xs.length; i++) {
    const half = (width / 2) * stretch(xs, ys, i);
    into.upper[i] = ys[i] - half;
    into.lower[i] = ys[i] + half;
  }
  return into;
}
