import { test } from "node:test";
import assert from "node:assert/strict";
import { colours, THEMES } from "../look/themes.ts";
import { createPainter, type View } from "./paint.ts";
import type { Water } from "./streams.ts";
import { STRIDE } from "./strips.ts";

/** A canvas that draws nothing and keeps what was written on it. */
function paper() {
  const written: string[] = [];
  const context = new Proxy({} as Record<string | symbol, unknown>, {
    get(own, key) {
      if (key in own) return own[key];
      if (key === "measureText") return (text: string) => ({ width: text.length * 8 });
      if (key === "fillText") return (text: string) => written.push(text);
      if (key === "createLinearGradient") return () => ({ addColorStop() {} });
      return () => undefined;
    },
    set(own, key, value) {
      own[key] = value;
      return true;
    },
  });
  const canvas = { width: 0, height: 0, setAttribute() {}, addEventListener() {}, remove() {}, getContext: (kind: string) => (kind === "2d" ? context : null) };
  return { canvas: canvas as unknown as HTMLCanvasElement, written };
}
const nothing = class {
  moveTo() {}
  lineTo() {}
  closePath() {}
};
Object.assign(globalThis, {
  Path2D: nothing,
  window: { devicePixelRatio: 1 },
  document: { createElement: () => paper().canvas },
});
const box = { prepend() {} } as unknown as HTMLElement;

/** Runs `test` with a graphics card that keeps the water of the last frame it was handed. */
function withCard(test: (water: () => Uint8Array) => void) {
  let last = new Uint8Array();
  const own: Record<string, unknown> = {
    bufferData: (_: number, data: Uint8Array) => (last = data.slice()),
    createProgram: () => ({}),
    createShader: () => ({}),
  };
  const gl = new Proxy(own, { get: (o, key) => o[key as string] ?? (/^[A-Z_\d]+$/.test(String(key)) ? 1 : () => null) });
  const { document } = globalThis;
  const card = () => ({ ...paper().canvas, getContext: (kind: string) => (kind === "webgl2" ? gl : null) });
  Object.assign(globalThis, { document: { createElement: card } });
  try {
    test(() => last);
  } finally {
    Object.assign(globalThis, { document });
  }
}

const NOW = 1_800_000_000;
function bars(rate: number): View {
  const water: Water = { at: [NOW - 1, NOW], streams: [{ app: "a.exe", name: "A", down: [rate, rate], up: [0, 0] }] };
  return {
    picture: "bars",
    key: "live",
    width: 800,
    height: 500,
    wall: 780,
    ink: { palette: colours(THEMES[0].light), scale: 1, display: "serif", displayScale: 1, faces: 0 },
    unit: "bits",
    each: "",
    floor: 0,
    veil: 0,
    water,
    bars: () => ({ down: rate, up: 0 }),
    lanes: [{ app: "a.exe", name: "A", shade: 0 }],
    gates: [{ y: 100, plate: 0, outline: null, cap: null } as unknown as NonNullable<View["gates"]>[number]],
    open: 40,
    from: NOW - 60,
    to: NOW,
    live: true,
    marks: [],
    only: null,
    cursor: null,
    streaks: false,
    still: false,
  };
}

const APPS = ["a.exe", "b.exe", "c.exe"];
/** Traffic that depends on nothing but the time, with its busiest moment in sight all along. */
const rateAt = (app: number, t: number) => (t === NOW - 30 ? 4e6 : 2e5 * (2 + Math.sin(t / 3 + app)));
function waterAt(newest: number, apps = APPS): Water {
  const at = Array.from({ length: 360 }, (_, i) => newest - 359 + i);
  const streams = apps.map((app) => {
    const n = APPS.indexOf(app);
    return { app, name: app, down: at.map((t) => rateAt(n, t)), up: at.map((t) => rateAt(n + 5, t) / 4) };
  });
  return { at, streams };
}
/** A river whose newest second is `water`'s, `ms` after the start. */
function river(water: Water, ms: number, change: Partial<View> = {}): View {
  const to = NOW - 1.75 + ms / 1000;
  const list = change.lanes ?? water.streams.map((s, i) => ({ app: s.app, name: "", shade: (i % 3) as 0 | 1 | 2 }));
  return {
    ...bars(0),
    picture: "river",
    veil: 0.16,
    water,
    lanes: list,
    gates: list.map((_, i) => ({ y: 60 + i * 80, shut: 0, cap: null })),
    from: to - 75,
    to,
    streaks: true,
    ...change,
  };
}

test("a river that has run for a while is the same as one that has just begun", () => {
  withCard((water) => {
    const painter = createPainter(box, paper().canvas);
    let now = waterAt(NOW);
    let ms = 0;
    /** Goes on for some seconds, and then holds the last frame against that of a new painter. */
    const compare = (what: string, seconds: number, view: () => View) => {
      for (const end = ms + seconds * 1000; ms < end; ms += 33) {
        const newest = NOW + Math.floor(ms / 1000);
        if (newest !== now.at[359]) now = waterAt(newest, now.streams.map((s) => s.app));
        painter.draw(view(), ms);
      }
      painter.draw(view(), ms);
      const ran = water();
      createPainter(box, paper().canvas).draw(view(), ms);
      assert.ok(ran.length > 0, `${what}: nothing was painted`);
      assert.deepEqual(Buffer.compare(ran, water()), 0, what);
    };
    compare("at rest", 6, () => river(now, ms));
    const other = [2, 0, 1].map((i) => ({ app: APPS[i], name: "", shade: i as 0 | 1 | 2 }));
    compare("another order", 6, () => river(now, ms, { lanes: other }));
    compare("another size", 6, () => river(now, ms, { lanes: other, width: 600, wall: 580, height: 400 }));
    now = waterAt(NOW + Math.floor(ms / 1000), APPS.slice(0, 2));
    compare("an app less", 6, () => river(now, ms));
  });
});

for (const picture of ["river", "chart"] as const) test(`a ${picture} reads its traffic once a second, not in every frame`, () => {
  let reads = 0;
  const counted = (values: number[]) =>
    new Proxy(values, {
      get(own, key, self) {
        reads++;
        return Reflect.get(own, key, self);
      },
    });
  const { at, streams } = waterAt(NOW);
  const water = { at, streams: streams.map((s) => ({ ...s, down: counted(s.down), up: counted(s.up) })) };
  withCard(() => {
    const painter = createPainter(box, paper().canvas);
    painter.draw(river(water, 0, { picture }), 0);
    const first = reads;
    reads = 0;
    painter.draw(river(water, 33, { picture }), 33);
    assert.ok(reads < first / 20, `${reads} reads after ${first} in the first frame`);
  });
});

test("bars keep their axis when a quiet PC starts a large download", () => {
  const { canvas, written } = paper();
  const painter = createPainter(box, canvas);
  // Next to nothing for a few seconds, and then 100 Mbps.
  let ms = 0;
  for (; ms < 3000; ms += 33) painter.draw(bars(100), ms);
  for (; ms < 4000; ms += 33) {
    written.length = 0;
    painter.draw(bars(12_500_000), ms);
    assert.ok(written.length > 0, `nothing was written at ${ms} ms`);
  }
  assert.ok(written.some((text) => text.includes("Mbps")), written.join(", "));
});

test("streams stay at their gates while the height of the picture changes", () => {
  withCard((water) => {
    const at = waterAt(NOW);
    const painter = createPainter(box, paper().canvas);
    /** The lowest water at the end of the canvas, which is in the last gate. */
    const lowest = () => {
      const data = water();
      const { buffer, byteOffset } = data.slice();
      const places = new Float32Array(buffer, byteOffset, data.length / 4);
      let y = 0;
      for (let i = 0; i < places.length; i += STRIDE / 4) if (Math.abs(places[i] - 800) < 0.01) y = Math.max(y, places[i + 1]);
      return y;
    };
    const gates = (by: number) => APPS.map((_, i) => ({ y: 60 + by + i * 80, shut: 0, cap: null }));
    painter.draw(river(at, 0), 0);
    painter.draw(river(at, 16), 16);
    const before = lowest();
    assert.ok(before > 200, "no water in the last gate");
    painter.draw(river(at, 32, { height: 530, gates: gates(30) }), 32);
    // What goes through a gate gets a little thicker with the river, and that is all.
    assert.ok(Math.abs(lowest() - before - 30) < 2, `the stream moved by ${lowest() - before}, its gate by 30`);
    // Apps that change places at the same height still take their time.
    painter.draw(river(at, 48, { height: 530, gates: gates(60) }), 48);
    assert.ok(lowest() - before < 45, "it was there at once");
  });
});

test("a river that was drawn at many widths is the same as one that never was", () => {
  withCard((water) => {
    const at = waterAt(NOW);
    const painter = createPainter(box, paper().canvas);
    let ms = 0;
    for (let i = 0; i < 60; i++, ms += 16) painter.draw(river(at, ms, { width: 500 + i * 5, wall: 494 + i * 5 }), ms);
    const next = waterAt(NOW + 1);
    painter.draw(river(next, ms), ms);
    const ran = water();
    createPainter(box, paper().canvas).draw(river(next, ms), ms);
    assert.ok(ran.length > 0, "nothing was painted");
    assert.equal(Buffer.compare(ran, water()), 0);
  });
});
