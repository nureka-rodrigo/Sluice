import { test } from "node:test";
import assert from "node:assert/strict";
import { calm, fitScale, leave, stack, surface, through, THREAD, turn, type Band } from "./river.ts";

const height = (b: Band) => b.low - b.top;

test("a stream is as thick as its traffic, upload on top of download", () => {
  const [a, b] = stack([{ down: 40, up: 10 }, { down: 20, up: 0 }], 2, (height) => 200 - height / 2, 4);
  assert.equal(height(a), 100);
  assert.equal(a.mid - a.top, 20, "upload is the upper part");
  assert.equal(a.low - a.mid, 80);
  assert.equal(height(b), 40);
  assert.equal(b.top - a.low, 4, "a gap of the ground between them");
  assert.equal(a.top + b.low, 400, "it lies where it was asked to");
});

test("an app that is barely alive is a thread, one that is silent is nothing", () => {
  const [a, b] = stack([{ down: 0.001, up: 0.001 }, { down: 0, up: 0 }], 1, () => 100, 4);
  assert.ok(Math.abs(height(a) - THREAD) < 1e-9);
  assert.equal(height(b), 0);
});

test("a thin stream takes less of a gap, so threads do not push the river apart", () => {
  const threads = stack(Array.from({ length: 6 }, () => ({ down: 0.001, up: 0 })), 1, () => 100, 4);
  assert.ok(threads[5].low - threads[0].top < 20);
});

test("the river fits its bed, and quiet traffic is not blown up", () => {
  assert.equal(fitScale(100, 500, 10), 5);
  assert.equal(fitScale(2, 500, 10), 50, "as if at least the floor were flowing");
  assert.equal(fitScale(0, 500, 10), 50);
});

test("at the wall a stream is squeezed into what its gate leaves open", () => {
  const band = { top: 0, mid: 20, low: 100 };
  const open = through(band, { y: 300, open: 38, shut: 0 })!;
  assert.equal(height(open), 36);
  assert.ok(open.top > 281 && open.low < 319);
  assert.ok(Math.abs((open.mid - open.top) / height(open) - 0.2) < 1e-9, "with the same share of upload");
  const half = through(band, { y: 300, open: 38, shut: 0.5 })!;
  assert.equal(height(half), 17);
  assert.ok(half.top >= 300, "the plate comes from above");
  assert.equal(through(band, { y: 300, open: 38, shut: 1 }), null);
  assert.equal(through({ top: 5, mid: 5, low: 5 }, { y: 300, open: 38, shut: 0 }), null, "nothing to let through");
});

test("a thin stream goes through the middle of the opening", () => {
  const thin = through({ top: 0, mid: 1, low: 3 }, { y: 300, open: 38, shut: 0 })!;
  assert.equal(height(thin), 3);
  assert.equal((thin.top + thin.low) / 2, 300);
});

test("a stream leaves the picture in the direction it had", () => {
  const level = leave({ top: 10, mid: 20, low: 50 }, { top: 10, mid: 20, low: 50 }, 4, 90);
  assert.deepEqual(level, { reach: 90, slope: { top: 0, mid: 0, low: 0 } });
  const falling = leave({ top: 12, mid: 22, low: 52 }, { top: 10, mid: 20, low: 50 }, 4, 90);
  assert.deepEqual(falling.slope, { top: 0.5, mid: 0.5, low: 0.5 });
});

test("a steep stream turns soon", () => {
  const steep = leave({ top: 50, mid: 60, low: 90 }, { top: 10, mid: 20, low: 50 }, 4, 90);
  assert.ok(steep.reach * steep.slope.top <= 60, `${steep.reach} px`);
  assert.ok(steep.reach < 90);
});

test("a stream that gets thinner does not cross itself on the way", () => {
  const band = { top: 20, mid: 25, low: 40 };
  const { reach, slope } = leave(band, { top: 18, mid: 24, low: 42 }, 4, 90);
  const left = band.low + slope.low * reach - (band.top + slope.top * reach);
  assert.ok(left >= 20 * 0.35, `${left} px`);
  assert.equal(leave({ top: 30, mid: 30, low: 30 }, { top: 18, mid: 24, low: 42 }, 4, 90).reach, 0, "a dry one has no way to go");
});

test("the river has a calm surface, and what changes is its depth", () => {
  const bed = { top: 10, depth: 400 };
  assert.equal(surface(400, bed), 10, "full to the brim");
  const [high, low] = [surface(300, bed), surface(100, bed)];
  assert.ok(low - high < 40, "the surface hardly moves");
  assert.ok(low + 100 < high + 300, "the bottom does");
});

test("water runs level or down to its gates, not up", () => {
  // Eight apps, the busiest first, with a gate every 60 px as on the bank.
  const bed = { top: 6, depth: 440 };
  const flows = [30, 16, 11, 8, 5, 3, 1, 0.5].map((down) => ({ down, up: 0 }));
  // Half as much as the most in sight, which is what fills the bed.
  const scale = (bed.depth - 32) / (2 * flows.reduce((n, f) => n + f.down, 0));
  const climbs = stack(flows, scale, (h) => surface(h, bed), 4).map((b, i) => (b.top + b.low) / 2 - (36 + 60 * (i + 0.5)));
  assert.ok(Math.max(...climbs) < 25, `climbs ${climbs.map(Math.round)}`);
});

test("the lines on the water do not follow every wave", () => {
  const wave = Array.from({ length: 101 }, (_, i) => 50 + (Math.abs(i - 50) < 6 ? 40 : 0));
  const line = calm(wave, 16);
  assert.ok(Math.max(...line) < 70, `${Math.max(...line)}`);
  assert.equal(line.length, wave.length);
  const slope = calm(Array.from({ length: 101 }, (_, i) => i * 2), 16);
  assert.ok(slope.every((y, i) => Math.abs(y - i * 2) < 1e-6), "but they do follow the stream");
});

test("a stream turns to its gate without a corner", () => {
  const band = { top: 100, mid: 110, low: 140 };
  const end = { top: 300, mid: 304, low: 330 };
  const way = { reach: 20, slope: { top: 0.5, mid: 0.5, low: 0.5 } };
  const { xs, bands } = turn({ x: 1000, band }, way, { x: 1200, band: end });
  assert.ok(xs.every((x, i) => x > (xs[i - 1] ?? 1000)), "always onwards");
  assert.equal(xs[xs.length - 1], 1200);
  assert.deepEqual(bands[bands.length - 1], end);
  const slope = (bands[0].top - band.top) / (xs[0] - 1000);
  assert.ok(slope > 0.4 && slope < 1, `it goes on the way it came, not at ${slope}`);
  const last = bands.length - 1;
  const arriving = (bands[last].top - bands[last - 1].top) / (xs[last] - xs[last - 1]);
  assert.ok(Math.abs(arriving) < 0.4, `it passes the gate level, not at ${arriving}`);
  assert.ok(bands.every((b) => b.top < b.mid && b.mid < b.low));
});
