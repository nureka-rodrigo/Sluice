import { test } from "node:test";
import assert from "node:assert/strict";
import { colours, THEMES } from "../look/themes.ts";
import { createPainter, type View } from "./paint.ts";
import type { Water } from "./streams.ts";

/** A canvas that draws nothing and keeps what was written on it. */
function paper() {
  const written: string[] = [];
  const context = new Proxy({} as Record<string | symbol, unknown>, {
    get(own, key) {
      if (key in own) return own[key];
      if (key === "measureText") return (text: string) => ({ width: text.length * 8 });
      if (key === "fillText") return (text: string) => written.push(text);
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
