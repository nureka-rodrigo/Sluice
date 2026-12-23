import { test } from "node:test";
import assert from "node:assert/strict";
import { berth, createStrips, dashes, ribbon, STRIDE, type Dash, type Strips } from "./strips.ts";

interface Vertex {
  x: number;
  y: number;
  ink: number[];
}

function vertices(s: Strips): Vertex[] {
  const { buffer, byteOffset, byteLength } = s.data();
  const view = new DataView(buffer, byteOffset, byteLength);
  return Array.from({ length: byteLength / STRIDE }, (_, i) => ({
    x: view.getFloat32(i * STRIDE, true),
    y: view.getFloat32(i * STRIDE + 4, true),
    ink: [8, 9, 10, 11].map((k) => view.getUint8(i * STRIDE + k)),
  }));
}

/** How much colour lies on the ground, as if fully opaque: every triangle's area by its mean alpha. */
function painted(s: Strips): number {
  const all = vertices(s);
  let sum = 0;
  for (let i = 2; i < all.length; i++) {
    const [a, b, c] = [all[i - 2], all[i - 1], all[i]];
    const area = Math.abs((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) / 2;
    sum += (area * (a.ink[3] + b.ink[3] + c.ink[3])) / 3 / 255;
  }
  return sum;
}

const near = (got: number, want: number, by: number, what?: string) =>
  assert.ok(Math.abs(got - want) <= by, `${what ?? "value"}: ${got}, not ${want}`);

test("as much is painted as there is between the lines, however thin that is", () => {
  for (const thick of [20, 3, 1, 0.4]) {
    const s = createStrips();
    s.start(0.5);
    s.add([0, 50, 100], [10, 10, 10], [10 + thick, 10 + thick, 10 + thick], "#336699", 1);
    near(painted(s), thick * 100, thick * 0.6, `${thick} px`);
  }
});

test("nothing is painted where a stream is silent", () => {
  const s = createStrips();
  s.start(0.5);
  s.add([0, 100], [10, 10], [10, 10], "#336699", 1);
  assert.equal(painted(s), 0);
});

test("an edge is as soft where it is steep as where it is level", () => {
  const rimOf = (ys: number[]) => {
    const s = createStrips();
    s.start(0.5);
    s.add([0, 10, 20], ys, ys.map((y) => y + 40), "#336699", 1);
    // The rim of the middle column: from nothing to the full colour.
    const [out, full] = vertices(s).filter((q) => q.x === 10).slice(0, 2);
    assert.deepEqual([out.ink[3], full.ink[3]], [0, 255]);
    return full.y - out.y;
  };
  near(rimOf([0, 0, 0]), 1, 1e-6, "level");
  near(rimOf([0, 10, 20]), Math.SQRT2, 1e-6, "at 45 degrees, measured straight down");
});

test("shapes do not hang together, and there is room for as many as come", () => {
  const s = createStrips();
  s.start(0.5);
  for (let i = 0; i < 2000; i++) s.add([i * 100, i * 100 + 10], [i, i], [i + 5, i + 5], "#336699", 1);
  near(painted(s), 2000 * 50, 200);
  s.start(0.5);
  assert.equal(s.data().byteLength, 0, "a new frame starts empty");
});

test("a colour is kept with its alpha worked in", () => {
  const s = createStrips();
  s.start(0.5);
  s.add([0, 100], [0, 0], [50, 50], "#FF8000", 0.5);
  const full = vertices(s).find((q) => q.ink[3] > 0)!;
  assert.deepEqual(full.ink, [128, 64, 0, 128]);
});

/** All dashes of a line. */
function cut(...line: [number[], number[], number[], { on: number; off: number; shift: number }]): Dash[] {
  const list: Dash[] = [];
  dashes(...line, (d) => list.push(structuredClone(d)));
  return list;
}

test("a dashed line starts and ends with the line, and moves with it", () => {
  const spans = (shift: number) =>
    cut([0, 50, 100], [0, 0, 0], [9, 9, 9], { on: 20, off: 30, shift }).map((d) => [d.xs[0], d.xs[d.xs.length - 1]]);
  assert.deepEqual(spans(0), [[0, 20], [50, 70]]);
  assert.deepEqual(spans(10), [[10, 30], [60, 80]]);
  assert.deepEqual(spans(-10), [[0, 10], [40, 60], [90, 100]], "cut off at both ends");
  assert.deepEqual(spans(5010), spans(10), "after any time");
  assert.deepEqual(spans(-5010), spans(-10), "and in both directions");
});

test("a dash follows the line it is on", () => {
  const [d] = cut([0, 100, 200], [0, 100, 0], [9, 9, 9], { on: 60, off: 300, shift: 70 });
  d.xs.forEach((x, i) => assert.ok(Math.abs(d.ys[i] - (x <= 100 ? x : 200 - x)) < 12, `${x} is at ${d.ys[i]}`));
  assert.ok(d.xs.length >= 4, "in several pieces, as it bends");
});

test("a dash bends without corners", () => {
  const xs = Array.from({ length: 101 }, (_, i) => i * 2);
  const [d] = cut(xs, xs.map((x) => (x - 100) ** 2 / 40), xs.map(() => 9), { on: 26, off: 300, shift: 87 });
  for (let i = 1; i < d.xs.length; i++) {
    const middle = (d.xs[i - 1] + d.xs[i]) / 2;
    const off = Math.abs((d.ys[i - 1] + d.ys[i]) / 2 - (middle - 100) ** 2 / 40);
    assert.ok(off < 0.15, `${off.toFixed(2)} px off the line at ${middle}`);
  }
});

test("a dash knows how little water there is along it, as there may be none", () => {
  const list = cut([0, 100, 200], [0, 0, 0], [10, 0, 10], { on: 40, off: 40, shift: 0 });
  assert.deepEqual(list.map((d) => [d.xs[0], Math.round(d.room)]), [[0, 6], [80, 0], [160, 6]]);
});

test("a line knows how far it is from the bank, straight across to it", () => {
  const xs = [0, 10, 20];
  const level = berth(xs, [6, 6, 6], [0, 0, 0], [30, 30, 30]);
  assert.deepEqual(level, [6, 6, 6]);
  const steep = berth(xs, [6, 16, 26], [0, 10, 20], [30, 40, 50]);
  near(steep[1], 6 / Math.SQRT2, 1e-9);
  assert.ok(berth(xs, [-4, -4, -4], [0, 0, 0], [30, 30, 30])[1] < 0, "and that it is on land");
});

test("a line is as thick where it is steep as where it is level", () => {
  const level = ribbon([0, 10, 20], [5, 5, 5], 2);
  assert.deepEqual([level.upper, level.lower], [[4, 4, 4], [6, 6, 6]]);
  const steep = ribbon([0, 10, 20], [0, 10, 20], 2);
  near(steep.lower[1] - steep.upper[1], 2 * Math.SQRT2, 1e-9);
});
