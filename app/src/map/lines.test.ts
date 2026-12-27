import { test } from "node:test";
import assert from "node:assert/strict";
import { lineTo, thickness } from "./lines.ts";
import { HOME, kept, MOST_ZOOM, zoomed } from "./view.ts";

test("thickness says how fast, in steps that can be seen from a kilobyte to a gigabit", () => {
  assert.equal(thickness(0), 0);
  const speeds = [1, 1_000, 50_000, 1_000_000, 12_000_000, 125_000_000];
  const wide = speeds.map(thickness);
  assert.deepEqual([...wide].sort((a, b) => a - b), wide);
  assert.ok(wide[0] >= 1 && wide[5] <= 8 && wide[5] > 3 * wide[1]);
  assert.equal(thickness(1e12), thickness(1e10));
});

test("a line bends towards the north, whichever way it goes, and ends where it should", () => {
  for (const [from, to] of [[{ x: 0, y: 100 }, { x: 200, y: 100 }], [{ x: 200, y: 100 }, { x: 0, y: 100 }]]) {
    const d = lineTo(from, to, 0);
    const n = d.match(/-?[\d.]+/g)!.map(Number);
    assert.deepEqual([n[0], n[1], n[4], n[5]], [from.x, from.y, to.x, to.y]);
    assert.ok(n[3] < 100, d);
  }
});

test("download and upload lie beside each other", () => {
  const at = (by: number) => lineTo({ x: 0, y: 0 }, { x: 100, y: 0 }, by).match(/-?[\d.]+/g)!.map(Number);
  assert.deepEqual([at(2)[1], at(-3)[1]], [2, -3]);
  assert.equal(at(2)[3] - at(-3)[3], 5);
});

test("a line within one place is no line", () => {
  assert.equal(lineTo({ x: 5, y: 5 }, { x: 5, y: 5 }, 0), "");
});

const BOX = { width: 800, height: 400 };

test("zooming keeps what is under the pointer where it is", () => {
  const v = zoomed(HOME, 2, { x: 600, y: 150 }, BOX);
  assert.equal(v.k, 2);
  // The point that was at 600, 150.
  assert.deepEqual([600 * v.k + v.x, 150 * v.k + v.y], [600, 150]);
  assert.equal(zoomed(v, 1000, { x: 0, y: 0 }, BOX).k, MOST_ZOOM);
  assert.deepEqual(zoomed(v, 0.01, { x: 0, y: 0 }, BOX), HOME);
});

test("the map cannot be pushed out of sight", () => {
  assert.deepEqual(kept({ k: 1, x: 90, y: -50 }, BOX), HOME);
  assert.deepEqual(kept({ k: 2, x: 90, y: -5000 }, BOX), { k: 2, x: 0, y: -400 });
});
