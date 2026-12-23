import { test } from "node:test";
import assert from "node:assert/strict";
import { chartSides, columnsIn, everyNth, fanWidth } from "./track.ts";

test("the way to the gates takes a fifth of a wide picture, and never most of a small one", () => {
  assert.equal(fanWidth(900), 180);
  assert.equal(fanWidth(2000), 215, "more would only be empty");
  assert.equal(fanWidth(470), 110, "streams need this much to turn");
  assert.ok(fanWidth(170) < 170 / 2, "in the popup most of it is still the past");
});

test("the chart keeps most of a small picture for its lines", () => {
  assert.deepEqual(chartSides(900, 1), { from: 78, to: 854 });
  const { from, to } = chartSides(170, 1);
  assert.ok(to - from > 80, `${from} to ${to}`);
  assert.ok(from >= 60, "the numbers of the axis need their room");
  assert.equal(chartSides(900, 1.5).from, 117, "and grow with the text");
});

test("columns stand close enough that bends have no corners, but not more of them than that takes", () => {
  for (const width of [420, 700, 1400]) {
    const apart = width / columnsIn(width);
    assert.ok(apart > 2 && apart < 3, `${apart} px in ${width}`);
  }
  assert.ok(columnsIn(240) >= 140, "in the popup as well");
  assert.ok(columnsIn(3400) <= 720, "a very wide screen is seen from further away");
});

test("labels are left out evenly until the rest fit", () => {
  assert.equal(everyNth(50, 80), 1);
  assert.equal(everyNth(50, 26), 2);
  assert.equal(everyNth(70, 26), 3);
  assert.equal(everyNth(50, 0), 1, "a single label has no neighbour");
});
