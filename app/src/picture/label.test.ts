import assert from "node:assert/strict";
import { test } from "node:test";
import { arcThrough, beside, findSpot, lettersOf, type Bed } from "./label.ts";

/** A stream over 1000 px, with a column every 5 px. */
function stream(middle: (x: number) => number, half: (x: number) => number): Bed {
  const xs = Array.from({ length: 201 }, (_, i) => i * 5);
  return { xs, upper: xs.map((x) => middle(x) - half(x)), lower: xs.map((x) => middle(x) + half(x)) };
}
const near = (a: number, b: number, by = 0.01) => assert.ok(Math.abs(a - b) <= by, `${a} is not near ${b}`);

test("a level stream gives a level line through its middle", () => {
  const { arc, room } = arcThrough(stream(() => 80, () => 20), 300, 500)!;
  near(arc.y, 80);
  near(arc.slope, 0);
  near(arc.bow, 0);
  near(room, 20);
});

test("the line leans and bows with the stream", () => {
  const leaning = arcThrough(stream((x) => 50 + x * 0.2, () => 20), 300, 500)!;
  near(leaning.arc.slope, 0.2);
  near(leaning.room, 20);
  const bowed = arcThrough(stream((x) => 100 + ((x - 400) / 100) ** 2 * 10, () => 20), 300, 500)!;
  near(bowed.arc.bow, 0.001);
  near(bowed.arc.y, 100);
  near(bowed.room, 20);
});

test("room is what the narrowest place leaves", () => {
  const pinched = stream(() => 80, (x) => (Math.abs(x - 420) < 12 ? 6 : 20));
  near(arcThrough(pinched, 300, 500)!.room, 6);
});

test("too short a piece has no line", () => {
  assert.equal(arcThrough(stream(() => 80, () => 20), 300, 304), null);
});

const wish = { sizes: [24, 18, 14], widthOf: (size: number) => size * 6, from: 100, to: 900, prefer: 600 };

test("a name takes the largest size that fits, near where it is wanted", () => {
  const spot = findSpot(stream(() => 80, () => 30), wish)!;
  assert.equal(spot.size, 24);
  near(spot.x, 600, 20);
  assert.equal(findSpot(stream(() => 80, () => 9), wish)!.size, 18);
});

test("a thread of water carries no name", () => {
  assert.equal(findSpot(stream(() => 80, () => 4), wish), null);
});

test("the lines on the water break off around a name", () => {
  const name = { x: 500, width: 200, size: 20, arc: { y: 80, slope: 0.1, bow: 0 } };
  const line = (from: number, off: number) => {
    const xs = [from, from + 13, from + 26];
    return beside(name, xs, xs.map((x) => 80 + 0.1 * (x - 500) + off));
  };
  assert.equal(line(480, 0), 0, "none runs through the letters");
  assert.equal(line(480, 8), 0);
  assert.equal(line(480, 20), 1, "there is room below them");
  assert.equal(line(480, -20), 1, "and above");
  assert.equal(line(620, 0), 1, "and after the last");
  assert.ok(line(603, 0) > 0 && line(603, 0) < 1, "one that comes near fades");
});

test("a name stays inside the piece it may use", () => {
  const spot = findSpot(stream(() => 80, (x) => (x < 200 ? 40 : 4)), { ...wish, from: 0 })!;
  assert.ok(spot.x - (spot.size * 6) / 2 >= 0);
  assert.equal(findSpot(stream(() => 80, (x) => (x < 200 ? 40 : 4)), { ...wish, from: 190 }), null);
});

test("a name keeps away from where the stream runs steeply", () => {
  // Level, but for a steep fall around the place that is wanted.
  const fall = stream((x) => 80 + 200 / (1 + Math.exp(-(x - 600) / 20)), () => 40);
  const spot = findSpot(fall, wish)!;
  assert.ok(Math.abs(spot.x - 600) > 100, `at ${spot.x}`);
});

test("the letters of a name can be set one by one, unless they are joined", () => {
  assert.deepEqual(lettersOf("VLC 3"), ["V", "L", "C", " ", "3"]);
  assert.deepEqual(lettersOf("微信"), ["微", "信"]);
  assert.equal(lettersOf("متصفح"), null);
  assert.equal(lettersOf("ब्राउज़र"), null);
});
