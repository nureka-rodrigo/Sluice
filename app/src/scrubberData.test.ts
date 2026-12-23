import assert from "node:assert/strict";
import { test } from "node:test";
import {
  areaPath,
  brush,
  fraction,
  halfHourAt,
  moveHandle,
  moveWindow,
  pairOf,
  selectionOf,
  snapTime,
  timeAt,
  visible,
  windowBucket,
} from "./scrubberData.ts";

const LO = 1_000_000;
const B = 60;
const HI = LO + 60 * B; // an hour of minute buckets

test("a window gets about 180 buckets or fewer, from a natural step", () => {
  assert.equal(windowBucket(10 * 60), 60);
  assert.equal(windowBucket(3_600), 60);
  assert.equal(windowBucket(3 * 3_600), 60);
  assert.equal(windowBucket(24 * 3_600), 900);
  assert.equal(windowBucket(7 * 86_400), 3_600);
  assert.equal(windowBucket(5 * 365 * 86_400), 86_400);
});

test("times snap to the overview's bucket edges, not to the clock", () => {
  assert.equal(snapTime(LO + 95, LO, B), LO + 120);
  assert.equal(snapTime(LO + 89, LO, B), LO + 60);
  // Day buckets that start at noon stay at noon.
  const noon = 43_200;
  assert.equal(snapTime(noon + 86_400 * 3 + 5_000, noon, 86_400), noon + 86_400 * 3);
});

test("a stroke over the strip picks what it went over, in either direction", () => {
  assert.deepEqual(brush(LO + 600, LO + 1_190, LO, HI, B), { from: LO + 600, to: LO + 1_200 });
  assert.deepEqual(brush(LO + 1_190, LO + 600, LO, HI, B), { from: LO + 600, to: LO + 1_200 });
  // Never less than two buckets, nor past an end.
  assert.deepEqual(brush(LO + 600, LO + 610, LO, HI, B), { from: LO + 600, to: LO + 720 });
  assert.deepEqual(brush(LO + 610, LO + 580, LO, HI, B), { from: LO + 480, to: LO + 600 });
  assert.deepEqual(brush(HI - 10, HI + 500, LO, HI, B), { from: HI - 120, to: HI });
  assert.deepEqual(brush(LO + 10, LO - 500, LO, HI, B), { from: LO, to: LO + 120 });
});

test("fractions and times convert both ways and stay inside the overview", () => {
  assert.equal(fraction(LO + 1_800, LO, HI), 0.5);
  assert.equal(fraction(LO - 10, LO, HI), 0);
  assert.equal(fraction(HI + 10, LO, HI), 1);
  assert.equal(fraction(5, 5, 5), 0);
  assert.equal(timeAt(0.5, LO, HI), LO + 1_800);
  assert.equal(timeAt(2, LO, HI), HI);
});

test("handles snap, stay inside the overview and keep two buckets between them", () => {
  const whole = { from: LO, to: HI };
  assert.deepEqual(moveHandle(whole, "from", LO + 1_000, LO, HI, B), { from: LO + 1_020, to: HI });
  assert.deepEqual(moveHandle(whole, "from", LO - 500, LO, HI, B), whole);
  assert.deepEqual(moveHandle(whole, "to", HI + 500, LO, HI, B), whole);
  // The start cannot pass the end.
  assert.deepEqual(moveHandle({ from: LO, to: LO + 600 }, "from", LO + 3_000, LO, HI, B), { from: LO + 480, to: LO + 600 });
  // The end cannot pass the start.
  assert.deepEqual(moveHandle({ from: LO + 600, to: HI }, "to", LO, LO, HI, B), { from: LO + 600, to: LO + 720 });
});

test("no selection means the whole overview, and an open end sits at its edge", () => {
  assert.deepEqual(pairOf(null, LO, HI), { from: LO, to: HI });
  assert.deepEqual(pairOf({ from: LO + 600, to: null }, LO, HI), { from: LO + 600, to: HI });
  // The overview slid on: a start that fell off the left edge is held at the edge.
  assert.deepEqual(pairOf({ from: LO - 900, to: LO + 1_200 }, LO, HI), { from: LO, to: LO + 1_200 });
});

test("a window that covers everything is no selection, and one at the right edge follows now", () => {
  assert.equal(selectionOf({ from: LO, to: HI }, LO, HI, B), null);
  assert.deepEqual(selectionOf({ from: LO + 600, to: HI }, LO, HI, B), { from: LO + 600, to: null });
  assert.deepEqual(selectionOf({ from: LO + 600, to: HI - 20 }, LO, HI, B), { from: LO + 600, to: null });
  assert.deepEqual(selectionOf({ from: LO, to: LO + 1_200 }, LO, HI, B), { from: LO, to: LO + 1_200 });
});

test("the half hour around a moment, at round times", () => {
  const at = 100 * 3_600 + 47 * 60;
  assert.deepEqual(halfHourAt(at, at + 7_200), { from: 100 * 3_600 + 30 * 60, to: 101 * 3_600 + 5 * 60 });
  // It does not reach into what is still to come.
  assert.deepEqual(halfHourAt(at, at + 60), { from: 100 * 3_600 + 30 * 60, to: null });
});

test("a selection that the overview has slid past is not visible", () => {
  assert.equal(visible(null, LO), false);
  assert.equal(visible({ from: LO + 600, to: null }, LO), true);
  assert.equal(visible({ from: LO + 600, to: LO + 1_200 }, LO), true);
  assert.equal(visible({ from: LO - 900, to: LO + 59 }, LO), false);
  assert.equal(visible({ from: LO - 900, to: LO - 100 }, LO), false);
});

test("the area path is a closed curve scaled to the largest value", () => {
  assert.equal(areaPath([], 100, 20), "");
  const path = areaPath([0, 5, 10], 90, 20);
  assert.ok(path.startsWith("M0,20.0 "), "starts on the baseline");
  assert.ok(path.endsWith("L90.0,20.0 Z"), "closes on the baseline");
  assert.ok(path.includes(" C"), "joins the points with curves, not straight segments");
  assert.ok(path.includes("75.0,2.0"), "the peak is 2px under the top");
  assert.ok(path.includes("15.0,20.0"), "zero is on the baseline");
  // All zeros stay flat instead of dividing by zero, and one value is fine.
  assert.ok(!areaPath([0, 0], 10, 10).includes("NaN"));
  assert.ok(!areaPath([7], 10, 10).includes("NaN"));
});

test("the curve never rises above a peak or dips below the baseline", () => {
  const h = 20;
  // Sharp spikes with silence between them: the case that makes a naive spline overshoot.
  const path = areaPath([0, 0, 10, 0, 0, 9, 1, 10, 0], 90, h);
  const ys = [...path.matchAll(/(-?\d+\.\d),(-?\d+\.\d)/g)].map((m) => Number(m[2]));
  assert.ok(ys.length > 10);
  assert.ok(Math.min(...ys) >= 2 - 1e-9, `highest point ${Math.min(...ys)} is no higher than the tallest value`);
  assert.ok(Math.max(...ys) <= h + 1e-9, `lowest point ${Math.max(...ys)} is no lower than the baseline`);
});

test("a window slides as a whole, snapped, keeping its length", () => {
  const w = { from: LO + 600, to: LO + 1_200 };
  assert.deepEqual(moveWindow(w, 1_000, LO, HI, B), { from: LO + 1_620, to: LO + 2_220 });
  assert.deepEqual(moveWindow(w, -250, LO, HI, B), { from: LO + 360, to: LO + 960 });
  assert.deepEqual(moveWindow(w, 20, LO, HI, B), w, "less than half a bucket does not move it");
});

test("a sliding window stops at the edges instead of shrinking", () => {
  const w = { from: LO + 600, to: LO + 1_200 };
  assert.deepEqual(moveWindow(w, -99_999, LO, HI, B), { from: LO, to: LO + 600 });
  assert.deepEqual(moveWindow(w, 99_999, LO, HI, B), { from: HI - 600, to: HI });
  // Slid to the right edge it follows now again.
  const edge = moveWindow(w, 99_999, LO, HI, B);
  assert.deepEqual(selectionOf(edge, LO, HI, B), { from: HI - 600, to: null });
});

test("a part of days begins and ends at midnight, also across a clock change", () => {
  const was = process.env.TZ;
  process.env.TZ = "Europe/Berlin";
  try {
    const at = (month: number, day: number, hour = 0) => new Date(2026, month - 1, day, hour).getTime() / 1000;
    // Edges that were counted in days of 24 hours from the winter before.
    assert.deepEqual(selectionOf({ from: at(6, 8, 1), to: at(6, 15, 1) }, at(1, 1), at(12, 24), 86_400), { from: at(6, 8), to: at(6, 15) });
    assert.deepEqual(selectionOf({ from: at(6, 8, 1), to: at(6, 8, 5) }, at(6, 1), at(6, 30), 3_600), { from: at(6, 8, 1), to: at(6, 8, 5) });
  } finally {
    if (was === undefined) delete process.env.TZ;
    else process.env.TZ = was;
  }
});
