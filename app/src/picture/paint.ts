// Draws the pictures: river, chart and bars. The river's water has a canvas of its own, under the one
// for everything else. A painter keeps what is still moving between frames, such as scales that ease
// and gates on their way, and reads everything else from the view it is handed. Lengths are CSS pixels.
import { axisRate, easeTop, holdScale, perByte, type AxisHold, type Measure } from "../live.ts";
import { mix } from "../look/colour.ts";
import type { Colours } from "../look/themes.ts";
import { createBrush, fadeOut, fit } from "./brush.ts";
import { along, arcThrough, beside, findSpot, HALF, leaning, lettersOf, type Arc, type Bed, type Written } from "./label.ts";
import type { Lane } from "./lanes.ts";
import { BEND, calm, fitScale, leave, stack, surface, through, turn, type Band, type Flow } from "./river.ts";
import { flowing, reader, type Water } from "./streams.ts";
import { berth, dashes, ribbon, type Ribbon } from "./strips.ts";
import { chartSides, columnsIn, everyNth, fanWidth } from "./track.ts";
import type { Mark } from "./times.ts";

/** What the canvas needs to know of the look. */
export interface Ink {
  palette: Colours;
  /** Text size against 100%. Everything that goes with text grows with it. */
  scale: number;
  /** The face for names, figures and labels, and its size against the one the picture was drawn with. */
  display: string;
  displayScale: number;
  /** Changes when a font has arrived, as what was measured before is wrong then. */
  faces: number;
}

/** What a stream ends at. */
export interface GateAt {
  /** The middle of its opening. */
  y: number;
  /** How far the plate should be down, 0 to 1. */
  shut: number;
  /** An upload cap in effect, in what the bars show. */
  cap: number | null;
}

export interface View {
  picture: "river" | "chart" | "bars";
  /** What is on show. Something else comes up anew, the same only moves on. */
  key: string;
  width: number;
  height: number;
  /** Where the wall begins. Streams go on through it to the end of the canvas. */
  wall: number;
  ink: Ink;
  unit: Measure;
  /** What an amount is for, as "per minute". Empty for speeds. */
  each: string;
  /** What fills the river at the least, and the share of its width over which it fades out on the left. */
  floor: number;
  veil: number;
  water: Water;
  /** What the bar of a lane shows. */
  bars: (app: string) => Flow;
  /** How long a value holds when no other follows, in seconds. */
  holds?: number;
  lanes: Lane[];
  /** One for each lane, or `null` when the streams end at a wall without any. */
  gates: GateAt[] | null;
  /** Height of an open gate. */
  open: number;
  /** The time on show, in unix seconds. */
  from: number;
  to: number;
  /** It runs with the clock, so there is always a next frame to finish a movement in. */
  live: boolean;
  /** Where the time axis has a label, newest first. */
  marks: Mark[];
  /** The one app that matters now, if any. The others step back. */
  only: string | null;
  /** The moment that is read, in unix seconds. */
  cursor: number | null;
  /** Lines that run along with the water, in with the download and out with the upload. */
  streaks: boolean;
  /** Everything is at its place at once. */
  still: boolean;
}

export interface Painter {
  /** Draws a frame. True while something moves that a slow frame rate would show. */
  draw: (view: View, nowMs: number) => boolean;
  /** The app whose stream was at this point in the last frame. */
  at: (x: number, y: number) => string | null;
  close: () => void;
}

const GAP = 4;
/** How much of its bed the river fills at its busiest moment. */
const FULL = 0.82;
/** The lines on the water take their direction from this far to both sides. */
const CALM = 44;
/** The lines on the water: where they lie in it, their dashes, and their speed in pixels per second. */
const LINES = [
  { share: 0.3, on: 26, off: 34, speed: 26 },
  { share: 0.68, on: 26, off: 46, speed: 35 },
];
/** Water that is nowhere thicker than this has no lines, at 100% text. */
const LINES_FROM = 14;
/** They fade out before they come to its edge, between these. */
const [NO_LINE, FULL_LINE] = [1.4, 4.5];
/** How fast things close in on their place, as a share per second: 1 - 1/e to the power of these. */
const EASE = { gate: 12, place: 9, dim: 10, fade: 9, grow: 1.6, shrink: 5, bar: 4 };
const DIMMED = 0.2;
/** What an app without any traffic comes to. */
const DRIED: Flow = { down: 0, up: 0 };
/** Sizes of the names on the water, at 100% text. */
const NAME_SIZES = [27, 23, 19, 16];
/** Time between two looks for a place for a name that has none. */
const LOOK_MS = 400;

/** The part of the canvas that time runs over. In the river, streams turn to their gates after it. */
export function track(view: Pick<View, "picture" | "wall" | "ink" | "gates">): { from: number; to: number } {
  if (view.picture === "chart") return chartSides(view.wall, view.ink.scale);
  if (view.gates === null) return { from: 0, to: view.wall };
  return { from: 0, to: view.wall - fanWidth(view.wall) };
}

/** Room under the picture for the labels of the time axis. */
const footOf = (ink: Ink) => 32 * ink.scale;

/** What a lane keeps between frames. */
interface Place {
  y: number;
  shut: number;
  dim: number;
  down: number;
  up: number;
}

/** A stream as it was last drawn. */
interface Shape {
  lane: Lane;
  bands: Band[];
  end: Band | null;
  place: Place;
  /** 0 to 1 while it comes or goes. */
  there: number;
  /** Where it sets out for after the last column. */
  way: { x: number; band: Band };
}

/** Reads one app's traffic at any time. */
type Reads = Record<"down" | "up" | "there", (t: number) => number>;

/** What a moment comes to. */
interface Column {
  /** One for each app. */
  flows: Flow[];
  /** All of them together. */
  all: Flow;
  sum: number;
  /** On the river. */
  bands: Band[];
  /** Which `laying` the bands are from. */
  laid: number;
}

/** A name on the water. It belongs to a moment, so it floats along with the stream it is on. */
interface Name {
  t: number;
  size: number;
  up: boolean;
  /** 0 to 1 while it comes or goes. */
  there: number;
  going: boolean;
  /** Where it was in the last frame. */
  at: Written | null;
}

/** A name in a certain size, measured. */
interface Letters {
  width: number;
  /** Each letter with the distance of its middle from the middle of the name. */
  list: { text: string; d: number }[] | null;
}

/** `box` holds the canvas and gets another one for the water. */
export function createPainter(box: HTMLElement, canvas: HTMLCanvasElement): Painter {
  const brush = createBrush(box);
  const c = canvas.getContext("2d")!;
  const places = new Map<string, Place>();
  let last: number | null = null;
  let tall = 0;
  let shown: { picture: View["picture"]; key: string } | null = null;
  let fade = 1;
  let scale: number | null = null;
  const axis: Record<"chart" | "bars", { hold: AxisHold | null; top: number | null }> = {
    chart: { hold: null, top: null },
    bars: { hold: null, top: null },
  };
  // The order before the last change, and how far that change has come.
  let order: Lane[] = [];
  let was: Lane[] = [];
  let turned = 1;
  let shapes: { xs: number[]; list: Shape[] } = { xs: [], list: [] };
  // The moments of a river or a chart by their time. From frame to frame they only slide along, and
  // working them all out thirty times a second makes a lot of garbage. They hold as long as `columnsOf`.
  const columns = new Map<number, Column>();
  // The two ends are at another time in every frame. What is out of use is filled again.
  const ends: Column[] = [];
  const spare: Column[] = [];
  let columnsOf: { readers: Map<string, Reads>; apps: string[] } | null = null;
  // Counts the times that their bands had to be laid in another way.
  let laying = 0;
  let laidBy = "";
  // For what is worked out in every frame. The arrays stay, as new ones would be garbage in no time.
  const [frameTimes, frameXs]: number[][] = [[], []];
  const cut: Column[] = [];
  const slices: Band[][] = [];
  const bend: { xs: number[]; bands: Band[] } = { xs: [], bands: [] };
  const [nameTop, nameLow]: number[][] = [[], []];
  // The edges of a stream and the lines on it.
  const [xsAll, top, mid, low, room, middle, eased, berths] = Array.from({ length: 8 }, (): number[] => []);
  const edges: Ribbon = { upper: [], lower: [] };
  let reads: { water: Water; river: boolean; holds: number | undefined; of: Map<string, Reads> } | null = null;
  const names = new Map<string, Name>();
  // When a name without a place looks for one again.
  const looks = new Map<string, number>();
  let measured = new Map<string, Letters>();
  let measuredWith = "";
  // Of the frame being drawn.
  let v!: View;
  let dt = 0;
  let nowMs = 0;
  let resized = false;
  let moving = false;

  /** `from` on its way to `to`. */
  function drift(from: number, to: number, speed: number, near: number): number {
    const next = v.still || Math.abs(to - from) <= near ? to : from + (to - from) * (1 - Math.exp(-dt * speed));
    if (next !== to && !v.live) moving = true;
    return next;
  }

  /** The same for what the eye follows, which gets every frame there is. */
  function move(from: number, to: number, speed: number, near = 0.002): number {
    const next = drift(from, to, speed, near);
    if (next !== to) moving = true;
    return next;
  }

  function draw(view: View, ms: number): boolean {
    v = view;
    dt = last === null ? 1 : Math.min(0.1, (ms - last) / 1000);
    nowMs = last = ms;
    resized = v.height !== tall;
    tall = v.height;
    moving = false;
    size();
    if (shown?.picture !== v.picture || shown.key !== v.key) {
      fade = shown === null ? 1 : 0;
      if (shown?.key !== v.key) {
        [scale, order, was, turned] = [null, [], [], 1];
        for (const a of Object.values(axis)) [a.hold, a.top] = [null, null];
      }
      shown = { picture: v.picture, key: v.key };
      shapes = { xs: [], list: [] };
      names.clear();
      looks.clear();
    }
    fade = move(fade, 1, EASE.fade, 0.01);

    const readers = readersOf();
    const flowOf = (app: string, t: number, into: Flow = { down: 0, up: 0, there: 1 }): Flow => {
      const r = readers.get(app);
      into.down = r ? r.down(t) : 0;
      into.up = r ? r.up(t) : 0;
      into.there = r ? r.there(t) : 1;
      return into;
    };
    v.lanes.forEach((lane, i) => settle(lane, v.gates?.[i], v.bars(lane.app)));

    if (v.picture !== "river" || v.lanes.length === 0) brush.clear();
    c.globalAlpha = fade;
    if (v.picture === "chart") chart(flowOf, [...readers.keys()]);
    else if (v.lanes.length === 0) dryBed();
    else if (v.picture === "river") river(flowOf);
    else bars();
    c.globalAlpha = 1;
    return moving;
  }

  /** The traffic of each app. It is the same until the next second comes in. */
  function readersOf(): Map<string, Reads> {
    const { water, holds } = v;
    const river = v.picture === "river";
    if (reads?.water !== water || reads.river !== river || reads.holds !== holds) {
      const read = (values: number[]) => (river ? flowing : reader)(water.at, values, holds);
      const of = new Map(
        water.streams.map((s) => {
          const alive = s.down.map((down, i) => (down + s.up[i] > 0 ? 1 : 0));
          return [s.app, { down: read(s.down), up: read(s.up), there: alive.includes(0) ? read(alive) : () => 1 }];
        }),
      );
      reads = { water, river, holds, of };
    }
    return reads.of;
  }

  function size() {
    const ratio = fit(canvas, v.width, v.height);
    c.setTransform(ratio, 0, 0, ratio, 0, 0);
    c.clearRect(0, 0, v.width, v.height);
    c.textBaseline = "alphabetic";
  }

  /** Moves a lane towards where it should be. */
  function settle(lane: Lane, gate: GateAt | undefined, now: Flow) {
    const dim = v.only === null || v.only === lane.app ? 1 : DIMMED;
    const { y, shut } = gate ?? { y: 0, shut: 0 };
    const p = places.get(lane.app);
    if (!p) {
      places.set(lane.app, { y, shut, dim, ...now });
      return;
    }
    // Only an app that changes places is on its way. With another height the page has put the gates elsewhere at once.
    p.y = resized ? y : move(p.y, y, EASE.place, 0.2);
    p.shut = move(p.shut, shut, EASE.gate);
    p.dim = move(p.dim, dim, EASE.dim, 0.01);
    const near = 50 + (now.down + now.up) / 500;
    p.down = drift(p.down, now.down, EASE.bar, near);
    p.up = drift(p.up, now.up, EASE.bar, near);
  }

  /**
   * The moments that are drawn. They stay the same from frame to frame and only slide along, so
   * that the shapes do not shimmer.
   */
  function moments(): number[] {
    const { from, to } = track(v);
    const count = columnsIn(to - from);
    if (!v.live) return between(v.water.at, count);
    const step = (v.to - v.from) / count;
    const ts = frameTimes;
    let k = 0;
    ts[k++] = v.from;
    // Counted, not added up, so that a moment is the same number in every frame.
    for (let n = Math.ceil(v.from / step); n * step < v.to; n++) if (n * step > v.from) ts[k++] = n * step;
    ts[k++] = v.to;
    ts.length = k;
    return ts;
  }

  /** Every measurement in sight, and the same number of moments from each to the next, so that no peak is missed. */
  function between(at: number[], columns: number): number[] {
    const inside = at.filter((t) => t > v.from && t < v.to);
    const parts = Math.max(1, Math.round(columns / (inside.length + 1)));
    const ends = [v.from, ...inside, v.to];
    const ts = [v.from];
    for (let i = 1; i < ends.length; i++) {
      for (let k = 1; k <= parts; k++) ts.push(ends[i - 1] + ((ends[i] - ends[i - 1]) * k) / parts);
    }
    return ts;
  }

  /** Puts the columns at `ts` into `cut`. Only those that were not there before are worked out. */
  function cutAt(ts: number[], apps: string[], flowOf: (app: string, t: number, into?: Flow) => Flow) {
    const readers = readersOf();
    const known = columnsOf;
    // Each width of the picture has moments of its own, so they pile up while it changes. One that stands still has
    // the same traffic all along, and nothing else would clear them.
    const piled = columns.size > 4 * ts.length;
    if (piled || known?.readers !== readers || known.apps.length !== apps.length || known.apps.some((a, i) => a !== apps[i])) {
      for (const c of columns.values()) spare.push(c);
      columns.clear();
      columnsOf = { readers, apps };
    }
    while (ends.length > 0) spare.push(ends.pop()!);
    cut.length = ts.length;
    for (let k = 0; k < ts.length; k++) {
      const t = ts[k];
      let c = columns.get(t);
      if (!c) {
        c = spare.pop() ?? { flows: [], all: { down: 0, up: 0 }, sum: 0, bands: [], laid: 0 };
        c.flows.length = apps.length;
        c.all.down = c.all.up = c.sum = c.laid = 0;
        for (let i = 0; i < apps.length; i++) {
          const f = (c.flows[i] = flowOf(apps[i], t, c.flows[i]));
          c.all.down += f.down;
          c.all.up += f.up;
          c.sum += f.down + f.up;
        }
        if (t > v.from && t < v.to) columns.set(t, c);
        else ends.push(c);
      }
      cut[k] = c;
    }
    // More than that is never needed, however many came back.
    spare.length = Math.min(spare.length, 2 * ts.length);
  }

  // River

  function river(flowOf: (app: string, t: number, into?: Flow) => Flow) {
    const { ink, water } = v;
    const s = ink.scale;
    const edge = track(v).to;
    const x = (t: number) => edge - ((v.to - t) / (v.to - v.from)) * edge;
    const ts = moments();

    if (v.lanes !== order) {
      const same = order.length === v.lanes.length && order.every((l, i) => l.app === v.lanes[i].app);
      if (!same && order.length > 0) {
        was = order;
        turned = 0;
      }
      order = v.lanes;
    }
    turned = move(turned, 1, EASE.place, 0.004);
    if (turned === 1) was = [];
    const all = [...order, ...was.filter((l) => !order.some((o) => o.app === l.app))];

    const apps = all.map((l) => l.app);
    cutAt(ts, apps, flowOf);
    let peak = 0;
    for (const c of cut) peak = Math.max(peak, c.sum);
    // What has been measured and is about to come into sight.
    let coming = peak;
    for (let i = water.at.length - 1; i >= 0 && water.at[i] > v.to; i--) {
      const soon = all.map((l) => flowOf(l.app, water.at[i]));
      coming = Math.max(coming, soon.reduce((n, f) => n + f.down + f.up, 0));
    }
    const bed = { top: 6 * s, low: v.height - footOf(ink) };
    const depth = (bed.low - bed.top) * FULL;
    const room = Math.max(20, depth - GAP * s * all.length);
    const wanted = fitScale(coming, room, v.floor);
    scale = scale === null ? wanted : drift(scale, wanted, wanted < scale ? EASE.shrink : EASE.grow, wanted * 0.002);
    // Whatever the easing says, nothing leaves the bed.
    scale = Math.min(scale, fitScale(peak, room, v.floor));

    const how = `${scale} ${bed.top} ${depth} ${s}`;
    if (how !== laidBy) [laidBy, laying] = [how, laying + 1];
    const under = { top: bed.top, depth };
    const start = (h: number) => surface(h, under);
    /** While apps change places there are two orders at once, and nothing is laid twice the same way. */
    const lay = (list: Lane[]) => {
      const rows = list.map((l) => apps.indexOf(l.app));
      const laid = cut.map((c) => stack(rows.map((i) => c.flows[i]), scale!, start, GAP * s));
      return new Map(list.map((l, i) => [l.app, laid.map((bands) => bands[i])]));
    };
    /** Else the apps are in the order of the flows. */
    const settled = () => {
      for (const c of cut) {
        if (c.laid === laying) continue;
        stack(c.flows, scale!, start, GAP * s, c.bands);
        c.laid = laying;
      }
      return new Map(
        apps.map((app, i) => {
          const slice = (slices[i] ??= []);
          slice.length = cut.length;
          for (let k = 0; k < cut.length; k++) slice[k] = cut[k].bands[i];
          return [app, slice];
        }),
      );
    };
    const now = was.length > 0 ? lay(order) : settled();
    const before = was.length > 0 ? lay(was) : null;
    const xs = frameXs;
    xs.length = ts.length;
    for (let k = 0; k < ts.length; k++) xs[k] = x(ts[k]);
    const laid = all.map((lane) => {
      const [a, b] = [before?.get(lane.app), now.get(lane.app)];
      return {
        lane,
        bands: a && b ? b.map((band, k) => part(a[k], band, turned)) : (b ?? a)!,
        there: !before || (a && b) ? 1 : b ? turned : 1 - turned,
      };
    });
    const end = xs.length - 1;
    // Far enough back to tell a direction.
    const back = xs.findLastIndex((at) => xs[end] - at >= 0.5);
    const way = leave(laid.map((l) => l.bands[end]), laid.map((l) => l.bands[back]), xs[end] - xs[back], (v.wall - edge) * BEND);
    shapes = {
      xs,
      list: laid.map((l, i) => {
        const place = places.get(l.lane.app)!;
        return {
          ...l,
          end: v.gates && through(l.bands[end], { y: place.y, open: v.open, shut: place.shut }),
          place,
          way: { x: edge + way.reach, band: way.bands[i] },
        };
      }),
    };
    const first = Math.max(0, x(water.at[0] ?? v.from));
    // Never without any width, as nothing is then on either side of it.
    const veil = { from: first, to: first + Math.max(0.01, edge * v.veil) };
    brush.begin(v.width, v.height, veil);
    for (const shape of shapes.list) stream(shape, edge);
    brush.end();
    shapes.list.forEach((shape, i) => name(shape, i, edge));
    if (v.veil > 0) fadeOut(c, veil, v.height);

    c.globalAlpha = fade;
    times(x);
    // How far down the water reaches between two places, on its way to the gates as well.
    measure(edge, bed.low - 4 * s, (left, right) => {
      let y = 0;
      for (const { bands, end: out, place } of shapes!.list) {
        xs.forEach((at, k) => at >= left && at <= right && (y = Math.max(y, bands[k].low)));
        if (right > edge && v.gates) y = Math.max(y, out ? out.low : place.y);
      }
      return y;
    });
    if (v.cursor !== null) hair(x(v.cursor), bed.top, bed.low);
  }

  function stream({ lane, bands, end, place, there, way }: Shape, edge: number) {
    const { ink, wall } = v;
    const { palette } = ink;
    const last = bands[bands.length - 1];
    const alpha = fade * there;
    const out = end && turn({ x: edge, band: last }, way, { x: wall, band: end }, bend);
    const count = bands.length + (out ? out.bands.length + 1 : 0);
    const xs = xsAll;
    for (const list of [xs, top, mid, low]) list.length = count;
    const put = (i: number, x: number, band: Band) => {
      xs[i] = x;
      top[i] = band.top;
      mid[i] = band.mid;
      low[i] = band.low;
    };
    for (let i = 0; i < bands.length; i++) put(i, shapes.xs[i], bands[i]);
    if (out) {
      for (let i = 0; i < out.bands.length; i++) put(bands.length + i, out.xs[i], out.bands[i]);
      put(count - 1, v.width, end);
    }
    // Water that steps back takes on the colour of the ground, so nothing shows through it.
    const tint = (colour: string) => mix(palette.water, colour, place.dim);
    // Download goes under the upload as well, so no line of ground shows where they meet.
    brush.strip(xs, top, low, tint(palette.downs[lane.shade]), alpha);
    brush.strip(xs, top, mid, tint(palette.up), alpha);

    // Where nothing gets through, the bed is dry.
    if (v.gates && !end && (place.shut > 0.5 || last.low > last.top)) {
      const y = (last.top + last.low) / 2;
      const reach = (wall - edge) * BEND;
      const p = new Path2D();
      p.moveTo(edge + 6, y);
      p.bezierCurveTo(edge + reach, y, wall - reach, place.y, wall - 10, place.y);
      dots(p, alpha * place.dim * 0.75);
    }

    if (!v.streaks) return;
    const label = names.get(lane.app);
    // Lines run along with the water: download comes in from the left, upload goes out through the gate.
    const lines = (upper: number[], lower: number[], colour: string, way: 1 | -1) => {
      room.length = middle.length = count;
      let thick = false;
      for (let i = 0; i < count; i++) {
        room[i] = lower[i] - upper[i];
        if (i < bands.length && room[i] > LINES_FROM * ink.scale) thick = true;
      }
      if (!thick) return;
      for (const { share, on, off, speed } of LINES) {
        for (let i = 0; i < count; i++) middle[i] = upper[i] + room[i] * share;
        const ys = calm(xs, middle, CALM, eased);
        dashes(xs, ys, berth(xs, ys, upper, lower, berths), { on, off, shift: way * (nowMs / 1000) * speed }, (d) => {
          let seen = Math.min(1, (d.room - NO_LINE) / (FULL_LINE - NO_LINE));
          if (label?.at) seen *= 1 - label.there * (1 - beside(label.at, d.xs, d.ys));
          if (seen <= 0) return;
          const line = ribbon(d.xs, d.ys, 1.2, edges);
          brush.strip(d.xs, line.upper, line.lower, colour, alpha * place.dim * 0.32 * seen);
        });
      }
    };
    lines(mid, low, palette.onDowns[lane.shade], 1);
    lines(top, mid, palette.onUp, -1);
  }

  /** The app's name on its stream, for as long as it lies well there. */
  function name({ lane, bands, place, there }: Shape, i: number, edge: number) {
    const { ink } = v;
    const x = (t: number) => edge - ((v.to - t) / (v.to - v.from)) * edge;
    const bed = (up: boolean): Bed => {
      nameTop.length = nameLow.length = bands.length;
      for (let k = 0; k < bands.length; k++) {
        nameTop[k] = up ? bands[k].top : bands[k].mid;
        nameLow[k] = up ? bands[k].mid : bands[k].low;
      }
      return { xs: shapes.xs, upper: nameTop, lower: nameLow };
    };
    let n = names.get(lane.app);
    if (!n) {
      if (nowMs < (looks.get(lane.app) ?? 0) && !v.still) return;
      looks.set(lane.app, nowMs + LOOK_MS);
      const thick = bands.reduce((sum, b) => sum + b.top + b.low - 2 * b.mid, 0);
      const up = thick < 0;
      const spot = findSpot(bed(up), {
        sizes: NAME_SIZES.map((size) => size * ink.scale),
        widthOf: (size) => lettersFor(lane.name, size).width,
        from: edge * 0.2,
        to: edge * 0.98,
        // Not all in one column.
        prefer: edge * (i % 2 ? 0.6 : 0.78),
      });
      if (!spot) return;
      n = { t: v.to - ((edge - spot.x) / edge) * (v.to - v.from), size: spot.size, up, there: 0, going: false, at: null };
      names.set(lane.app, n);
    }
    const letters = lettersFor(lane.name, n.size);
    const middle = x(n.t);
    const line = arcThrough(bed(n.up), middle - letters.width / 2, middle + letters.width / 2);
    // Once written it stays, even where it would not be started, until the stream leaves or gets too thin.
    n.going ||= line === null || middle - letters.width / 2 < edge * 0.07 || line.room < n.size * HALF * 0.72;
    n.there = move(n.there, n.going ? 0 : 1, EASE.fade * 0.6, 0.02);
    if (n.there === 0 || line === null) {
      names.delete(lane.app);
      return;
    }
    c.fillStyle = n.up ? ink.palette.onUp : ink.palette.onDowns[lane.shade];
    c.globalAlpha = n.there * fade * place.dim * there;
    write(lane.name, letters, line.arc, middle, n.size);
    n.at = { x: middle, width: letters.width, size: n.size, arc: line.arc };
  }

  const nameFont = (size: number) => `italic 500 ${size * v.ink.displayScale}px ${v.ink.display}`;

  function lettersFor(text: string, size: number): Letters {
    const { ink } = v;
    const face = `${ink.display} ${ink.displayScale} ${ink.scale} ${ink.faces}`;
    if (face !== measuredWith) [measured, measuredWith] = [new Map(), face];
    const key = `${size} ${text}`;
    let found = measured.get(key);
    if (!found) {
      c.font = nameFont(size);
      const width = c.measureText(text).width;
      let head = "";
      let before = 0;
      const list = lettersOf(text)?.map((letter) => {
        head += letter;
        const after = c.measureText(head).width;
        const d = (before + after) / 2 - width / 2;
        before = after;
        return { text: letter, d };
      });
      found = { width, list: list ?? null };
      measured.set(key, found);
    }
    return found;
  }

  /** Writes a name along an arc, letter by letter when the arc bends enough to be seen. */
  function write(text: string, { width, list }: Letters, arc: Arc, x: number, size: number) {
    c.font = nameFont(size);
    c.textAlign = "center";
    // The letters stand with their middle, not their foot, on the arc.
    const foot = size * 0.31;
    const cos = Math.cos(Math.atan(arc.slope));
    const letter = (what: string, d: number) => {
      const turn = Math.atan(leaning(arc, d * cos));
      c.save();
      c.translate(x + d * cos, along(arc, d * cos));
      c.rotate(turn);
      c.fillText(what, 0, foot);
      c.restore();
    };
    if (list === null || Math.abs(arc.bow) * (width / 2) ** 2 < 0.7) letter(text, 0);
    else for (const l of list) letter(l.text, l.d);
  }

  function dots(path: Path2D, alpha: number) {
    c.strokeStyle = v.ink.palette.waterSoft;
    c.globalAlpha = alpha;
    c.lineWidth = 1.6;
    c.lineCap = "round";
    c.setLineDash([0.1, 7]);
    c.stroke(path);
    c.setLineDash([]);
    c.lineCap = "butt";
  }

  /** A river without water: nobody measures, or nothing has moved. */
  function dryBed() {
    const low = v.height - footOf(v.ink);
    const [middle, wide] = [low / 2, low * 0.62];
    const n = 5;
    for (let i = 0; i < n; i++) {
      const p = new Path2D();
      const y = (x: number) => {
        const bend = Math.sin((x / v.wall) * 5 + 0.6) * low * 0.05;
        const narrow = 0.72 + 0.28 * Math.sin((x / v.wall) * 3.4 + 1.2);
        return middle + bend + (i / (n - 1) - 0.5) * wide * narrow;
      };
      p.moveTo(0, y(0));
      for (let x = 12; x < v.wall - 8; x += 12) p.lineTo(x, y(x));
      dots(p, fade * 0.45);
    }
    c.globalAlpha = fade;
  }

  // Text and rules

  const labelFont = () => `italic 400 ${15 * v.ink.scale * v.ink.displayScale}px ${v.ink.display}`;

  /** Letters with a rim of water around them, as names on a map have, so they can be read on a stream. */
  function label(text: string, x: number, y: number, align: CanvasTextAlign, rim = false) {
    const { ink } = v;
    c.textAlign = align;
    c.font = labelFont();
    if (rim) {
      c.strokeStyle = ink.palette.water;
      c.lineWidth = 4;
      c.lineJoin = "round";
      c.strokeText(text, x, y);
    }
    c.fillStyle = ink.palette.waterSoft;
    c.fillText(text, x, y);
  }

  /** The moments under the picture, as many as there is room for. */
  function times(x: (t: number) => number) {
    const s = v.ink.scale;
    const y = v.height - 10 * s;
    c.font = labelFont();
    const wide = Math.max(0, ...v.marks.map((m) => c.measureText(m.text).width)) + 14 * s;
    const every = everyNth(wide, v.marks.length > 1 ? Math.abs(x(v.marks[1].t) - x(v.marks[0].t)) : 0);
    v.marks.forEach((m, i) => {
      const at = x(m.t);
      const half = c.measureText(m.text).width / 2;
      if (i % every === 0 && at > half + 7 * s && at < v.wall - half) label(m.text, at, y, "center", true);
    });
  }

  /** The bar that says how thick a speed or an amount is drawn. */
  function measure(edge: number, low: number, lowest: (left: number, right: number) => number) {
    const { ink, unit } = v;
    const per = perByte(unit);
    const most = (64 * ink.scale * per) / scale!;
    const power = 10 ** Math.floor(Math.log10(most));
    const nice = [5, 2, 1].find((m) => m * power <= most)! * power;
    const h = (nice / per) * scale!;
    const text = `${axisRate(nice, nice, unit)} ${v.each}`.trim();
    c.font = labelFont();
    const wide = c.measureText(text).width + 13;
    // Beside the river where there is room, else on it. A picture that stands still may have some at its start.
    const beside = Math.min(edge, v.wall - wide - 21);
    const start = 24 * ink.scale;
    const free = (at: number) => lowest(at - 6, at + wide) < low - h - 6 * ink.scale;
    const x = v.live || free(beside) || !free(start) ? beside : start;
    const bar = new Path2D();
    for (const y of [low, low - h]) {
      bar.moveTo(x - 4, y);
      bar.lineTo(x + 6, y);
    }
    bar.moveTo(x + 1, low);
    bar.lineTo(x + 1, low - h);
    c.strokeStyle = ink.palette.water;
    c.lineWidth = 5;
    c.stroke(bar);
    c.strokeStyle = ink.palette.waterSoft;
    c.lineWidth = 1.5;
    c.stroke(bar);
    label(text, x + 13, low - h / 2 + 5 * ink.scale, "left", true);
  }

  function hair(x: number, top: number, low: number) {
    c.strokeStyle = v.ink.palette.ink;
    c.lineWidth = 1;
    c.beginPath();
    c.moveTo(Math.round(x) + 0.5, top);
    c.lineTo(Math.round(x) + 0.5, low);
    c.stroke();
  }

  /** The axis top for a peak in bytes per second. It is steady, and moves in one go when it has to. */
  function topFor(kind: "chart" | "bars", peak: number): { step: number; top: number; unitOf: number } {
    const a = axis[kind];
    a.hold = holdScale(a.hold, peak * perByte(v.unit), v.unit, nowMs);
    const { top, step } = a.hold.scale;
    a.top = v.still ? top : easeTop(a.top, top, dt * 1000);
    if (a.top !== top) moving = true;
    return { step, top: a.top, unitOf: top };
  }

  /** Every step of the axis up to its top, zero included. */
  function* steps({ step, top }: { step: number; top: number }) {
    for (let value = 0; value <= top * 1.001; value += step) yield value;
  }

  function rule(x0: number, y0: number, x1: number, y1: number) {
    c.strokeStyle = v.ink.palette.waterLine;
    c.lineWidth = 1;
    c.beginPath();
    c.moveTo(x0, y0);
    c.lineTo(x1, y1);
    c.stroke();
  }

  // Chart

  function chart(flowOf: (app: string, t: number, into?: Flow) => Flow, apps: string[]) {
    const { ink, unit } = v;
    const s = ink.scale;
    const { from: x0, to: x1 } = track(v);
    const [y0, y1] = [(v.each ? 36 : 14) * s, v.height - 36 * s];
    const per = perByte(unit);
    // Nothing is said about the time before the first measurement.
    const first = v.water.at[0] ?? v.to;
    const ts = moments().filter((t) => t >= first || t === v.to);
    const x = (t: number) => x1 - ((v.to - t) / (v.to - v.from)) * (x1 - x0);
    const sum = (t: number): Flow => {
      const all = { down: 0, up: 0 };
      for (const app of apps) {
        const f = flowOf(app, t);
        all.down += f.down;
        all.up += f.up;
      }
      return all;
    };
    cutAt(ts, apps, flowOf);
    const total = cut.map((c) => c.all);
    const scaleTo = topFor("chart", total.reduce((n, f) => Math.max(n, f.down, f.up), 0));
    const y = (rate: number) => y1 - ((rate * per) / scaleTo.top) * (y1 - y0);

    const line = (values: Flow[], pick: (f: Flow) => number) => {
      const p = new Path2D();
      p.moveTo(x(ts[0]), y(pick(values[0])));
      for (let i = 1; i < ts.length; i++) p.lineTo(x(ts[i]), y(pick(values[i])));
      return p;
    };
    const down = (f: Flow) => f.down;
    const up = (f: Flow) => f.up;
    const layers = [{ values: total, alpha: v.only === null ? 1 : DIMMED }];
    if (v.only !== null) {
      const i = apps.indexOf(v.only);
      layers.push({ values: cut.map((c) => c.flows[i] ?? DRIED), alpha: 1 });
    }
    // Each line tints what is under it. What is in front covers the tint behind, so they never mix.
    for (const { values, alpha } of layers) {
      for (const [pick, colour] of [[down, ink.palette.down], [up, ink.palette.up]] as const) {
        const area = line(values, pick);
        area.lineTo(x1, y1);
        area.lineTo(x(ts[0]), y1);
        area.closePath();
        c.globalAlpha = fade;
        c.fillStyle = ink.palette.water;
        c.fill(area);
        c.globalAlpha = fade * alpha * 0.17;
        c.fillStyle = colour;
        c.fill(area);
      }
    }
    c.globalAlpha = fade;
    for (const value of steps(scaleTo)) {
      const at = Math.round(y(value / per)) + 0.5;
      rule(x0, at, x1, at);
      label(axisRate(value, scaleTo.unitOf, unit), x0 - 10 * s, at + 4.5 * s, "right");
    }
    if (v.each) label(v.each, x0, y0 - 14 * s, "left");

    c.lineWidth = 2;
    c.lineJoin = "round";
    for (const { values, alpha } of layers) {
      c.globalAlpha = fade * alpha;
      c.strokeStyle = ink.palette.down;
      c.stroke(line(values, down));
      c.strokeStyle = ink.palette.up;
      c.stroke(line(values, up));
    }
    c.globalAlpha = fade;
    times(x);

    if (v.cursor === null) return;
    const at = x(v.cursor);
    hair(at, y0, y1);
    const f = v.only === null ? sum(v.cursor) : flowOf(v.only, v.cursor);
    for (const [rate, colour] of [[f.down, ink.palette.down], [f.up, ink.palette.up]] as const) {
      dot(at, y(rate), 5.6, ink.palette.water);
      dot(at, y(rate), 3.8, colour);
    }
  }

  function dot(x: number, y: number, r: number, colour: string) {
    c.beginPath();
    c.arc(x, y, r, 0, 2 * Math.PI);
    c.fillStyle = colour;
    c.fill();
  }

  // Bars

  function bars() {
    const { ink, unit } = v;
    const s = ink.scale;
    const per = perByte(unit);
    const base = v.wall - 16;
    const wide = base - 48 * s;
    const rows = v.lanes.map((lane, i) => ({ p: places.get(lane.app)!, cap: v.gates?.[i].cap ?? null }));
    const scaleTo = topFor("bars", rows.reduce((n, { p, cap }) => Math.max(n, p.down, p.up, cap ?? 0), 0));
    const long = (rate: number) => ((rate * per) / scaleTo.top) * wide;
    const marks = [...steps(scaleTo)].map((value) => ({ value, at: Math.round(base - long(value / per)) + 0.5, text: axisRate(value, scaleTo.unitOf, unit) }));
    c.font = labelFont();
    const every = everyNth(Math.max(...marks.map((m) => c.measureText(m.text).width)) + 14 * s, long(scaleTo.step / per));
    marks.forEach(({ value, at, text }, i) => {
      rule(at, 0, at, v.height - footOf(ink));
      if (value === 0) label(text, v.wall - 8, v.height - 10 * s, "right");
      else if (i % every === 0) label(text, at, v.height - 10 * s, "center");
    });
    const h = 11 * s;
    for (const { p, cap } of rows) {
      c.globalAlpha = fade * p.dim;
      const bar = (rate: number, y: number, colour: string) => {
        if (rate <= 0) return;
        const l = Math.max(1.5, long(rate));
        const r = Math.min(4, l);
        c.fillStyle = colour;
        c.beginPath();
        c.roundRect(base - l, y, l, h, [r, 0, 0, r]);
        c.fill();
      };
      bar(p.up, p.y - h - 1, ink.palette.up);
      bar(p.down, p.y + 1, ink.palette.down);
      if (cap !== null) {
        c.fillStyle = ink.palette.gate;
        c.fillRect(base - long(cap) - 1.5, p.y - h - 6 * s, 3, h + 10 * s);
      }
    }
  }

  function at(x: number, y: number): string | null {
    const { xs, list } = shapes;
    const k = xs.findIndex((column) => column >= x);
    if (k < 0) return null;
    // A thread is hard to hit, so near counts.
    const near = 4;
    const hit = list.find(({ bands: { [k]: b } }) => b.low > b.top && y >= b.top - near && y <= b.low + near);
    return hit?.lane.app ?? null;
  }

  return { draw, at, close: brush.close };
}

/** A band on its way from one place to another. */
function part(a: Band, b: Band, t: number): Band {
  const mix = (x: number, y: number) => x + (y - x) * t;
  return { top: mix(a.top, b.top), mid: mix(a.mid, b.mid), low: mix(a.low, b.low) };
}
