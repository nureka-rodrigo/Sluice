import { test } from "node:test";
import assert from "node:assert/strict";
import type { TrafficReply } from "../types";
import { around, pastOf, readPast, stepFor } from "./past.ts";

// Days are those of the calendar here, so these tests have a place too.
process.env.TZ = "UTC";

const MINUTE = 60;
const HOUR = 3600;
const DAY = 86400;

type Reply = Pick<TrafficReply, "bucket_secs" | "buckets" | "streams">;

/** `down` of two apps in every bucket. Uploads are a tenth of that. */
function reply(start: number, bucket: number, a: number[], b: number[]): Reply {
  const up = (values: number[]) => values.map((v) => v / 10);
  return {
    bucket_secs: bucket,
    buckets: a.map((v, i) => ({ start: start + i * bucket, down: v + b[i], up: (v + b[i]) / 10 })),
    streams: [
      { app: "a.exe", name: "A", down: a, up: up(a) },
      { app: "b.exe", name: "B", down: b, up: up(b) },
    ],
  };
}
/** Long after everything in these replies, so no bucket is still filling. */
const LATER = { now: 1e9, offset: 0, whole: true };

test("a long time is drawn in steps that the eye can follow", () => {
  assert.equal(stepFor(HOUR, MINUTE), MINUTE);
  assert.equal(stepFor(DAY, 5 * MINUTE), 15 * MINUTE);
  assert.equal(stepFor(7 * DAY, HOUR), HOUR);
  assert.equal(stepFor(30 * DAY, DAY), DAY);
  assert.equal(stepFor(365 * DAY, DAY), 7 * DAY);
  // Never finer than what the service kept.
  assert.equal(stepFor(HOUR, HOUR), HOUR);
});

test("buckets go into steps, and nothing is lost on the way", () => {
  const past = pastOf(reply(600, 300, [10, 20, 30, 40, 50, 60], [1, 1, 1, 1, 1, 1]), { ...LATER, step: 900 })!;
  // Steps begin at round times, so the first one here is only a part of one.
  assert.deepEqual(past.steps.map((m) => [m.at, m.until, m.down]), [[600, 900, 11], [900, 1800, 93], [1800, 2400, 112]]);
  assert.deepEqual([past.from, past.to, past.step], [600, 2400, 900]);
  assert.equal(past.steps.reduce((n, m) => n + m.down, 0), 216);
  const a = past.water.streams.find((s) => s.app === "a.exe")!;
  // A part of a step is drawn as thick as the whole would be at its pace.
  assert.deepEqual(a.down, [30, 30, 90, 165, 165]);
});

test("steps begin at round local times", () => {
  // Half past the hour in universal time is a full hour here.
  const offset = 5.5 * HOUR;
  const start = 100 * DAY - offset;
  const past = pastOf(reply(start, HOUR, [1, 1, 1, 1], [0, 0, 0, 0]), { ...LATER, offset, step: 2 * HOUR })!;
  assert.deepEqual(past.steps.map((m) => m.at - start), [0, 2 * HOUR]);
});

test("weeks begin on Monday", () => {
  // Day 4 was the first Monday, 5 January 1970.
  const past = pastOf(reply(DAY, DAY, new Array(20).fill(1), new Array(20).fill(0)), { ...LATER, step: 7 * DAY })!;
  assert.deepEqual(past.steps.map((m) => m.at / DAY), [1, 4, 11, 18]);
});

test("each step lies in its middle, and the first and the last reach the ends of the picture", () => {
  const { water } = pastOf(reply(0, MINUTE, [10, 20, 30], [0, 0, 0]), LATER)!;
  assert.deepEqual(water.at, [0, 30, 90, 150, 180]);
  assert.deepEqual(water.streams.find((s) => s.app === "a.exe")!.down, [10, 10, 20, 30, 30]);
});

test("a step that is still filling is drawn at its pace and read as it is", () => {
  const past = pastOf(reply(0, MINUTE, [600, 300], [0, 0]), { ...LATER, now: 90 })!;
  assert.equal(past.water.streams[0].down.at(-1), 600);
  assert.equal(readPast(past, 100)!.down, 300);
});

test("the first seconds of a step say little, so it goes on from the one before", () => {
  const drawn = (bytes: number, seconds: number) =>
    Math.round(pastOf(reply(0, MINUTE, [600, bytes], [0, 0]), { ...LATER, now: 60 + seconds })!.water.streams[0].down.at(-1)!);
  // Neither blown up by a burst nor dry because nothing has come yet.
  assert.ok(drawn(30, 1) > 600 && drawn(30, 1) < 700, String(drawn(30, 1)));
  assert.ok(drawn(0, 1) > 550 && drawn(0, 1) < 600, String(drawn(0, 1)));
  // The longer it lasts, the more it counts.
  assert.ok(drawn(0, 30) < 150);
  assert.ok(drawn(0, 59) < 5);
  assert.equal(drawn(0, 60), 0);
});

test("a step of several buckets is still filling between two of them", () => {
  const past = pastOf(reply(0, 300, [300, 300, 300, 600], [0, 0, 0, 0]), { ...LATER, now: 1200, step: 900 })!;
  const last = past.water.streams[0].down.at(-1)!;
  assert.ok(last > 900 && last < 1800, String(last));
});

test("today is drawn as much as it has been so far", () => {
  const past = pastOf(reply(0, DAY, [600, 300], [0, 0]), { ...LATER, now: DAY + HOUR })!;
  assert.equal(past.water.streams[0].down.at(-1), 300);
});

test("time before the first traffic is not known to be quiet", () => {
  const r = reply(0, MINUTE, [0, 0, 5, 0, 5], [0, 0, 0, 0, 0]);
  assert.equal(pastOf(r, LATER)!.water.at[0], 120);
  assert.equal(pastOf(r, LATER)!.from, 0, "the picture still shows all of the time that was asked for");
  // With a filter on, an empty start only means that nothing matched.
  assert.equal(pastOf(r, { ...LATER, whole: false })!.water.at[0], 0);
});

test("nothing to draw is no picture", () => {
  assert.equal(pastOf({ bucket_secs: 60, buckets: [], streams: [] }, LATER), null);
  const quiet = pastOf(reply(0, MINUTE, [0, 0], [0, 0]), LATER)!;
  assert.deepEqual(quiet.water, { at: [], streams: [] });
  assert.equal(quiet.steps.length, 2);
});

test("a moment says what moved in its step, busiest first", () => {
  const past = pastOf(reply(0, MINUTE, [10, 20, 0], [30, 5, 0]), LATER)!;
  const first = readPast(past, 59)!;
  assert.deepEqual([first.at, first.until, first.down, first.up], [0, 60, 40, 4]);
  assert.deepEqual(first.apps.map((a) => a.app), ["b.exe", "a.exe"]);
  assert.deepEqual(readPast(past, 60)!.apps.map((a) => a.app), ["a.exe", "b.exe"]);
  assert.deepEqual(readPast(past, 150)!.apps, []);
  // The right edge still belongs to the last step.
  assert.equal(readPast(past, 180)!.at, 120);
  assert.equal(readPast(past, 181), null);
  assert.equal(readPast(past, -1), null);
});

test("a click picks a step with the ones beside it, and a day alone", () => {
  const minutes = pastOf(reply(0, MINUTE, new Array(10).fill(1), new Array(10).fill(0)), LATER)!;
  assert.deepEqual(around(minutes, 5 * MINUTE + 59, LATER.now), { from: 4 * MINUTE, to: 7 * MINUTE });
  assert.deepEqual(around(minutes, 10, LATER.now), { from: 0, to: 2 * MINUTE });
  assert.deepEqual(around(minutes, 600, LATER.now), { from: 8 * MINUTE, to: 10 * MINUTE });
  assert.equal(around(minutes, 700, LATER.now), null);
  const days = pastOf(reply(0, DAY, new Array(10).fill(1), new Array(10).fill(0)), LATER)!;
  assert.deepEqual(around(days, 3.5 * DAY, LATER.now), { from: 3 * DAY, to: 4 * DAY });
  // All there is needs no picking.
  const three = pastOf(reply(0, MINUTE, [1, 1, 1], [0, 0, 0]), LATER)!;
  assert.equal(around(three, 90, LATER.now), null);
});

test("a click on a step that is still filling picks everything up to now", () => {
  const now = 9 * DAY + HOUR;
  const days = pastOf(reply(0, DAY, new Array(10).fill(1), new Array(10).fill(0)), { ...LATER, now })!;
  assert.deepEqual(around(days, 9.5 * DAY, now), { from: 9 * DAY, to: null });
  assert.deepEqual(around(days, 8.5 * DAY, now), { from: 8 * DAY, to: 9 * DAY });
  const minutes = pastOf(reply(0, MINUTE, new Array(10).fill(1), new Array(10).fill(0)), { ...LATER, now: 570 })!;
  assert.deepEqual(around(minutes, 500, 570), { from: 7 * MINUTE, to: null });
});

test("time that has not come yet is no water, and never a number that is none", () => {
  const { water } = pastOf(reply(0, HOUR, [600, 300, 0, 0], [0, 0, 0, 0]), { ...LATER, now: 1.5 * HOUR })!;
  for (const s of water.streams) assert.ok([...s.down, ...s.up].every(Number.isFinite), JSON.stringify(s.down));
});

test("days on the other side of a clock change keep their names and their week", () => {
  process.env.TZ = "Europe/Berlin";
  try {
    const midnight = (month: number, day: number) => new Date(2026, month - 1, day).getTime() / 1000;
    // From Monday the 19th of October, and the clocks go back on Sunday the 25th.
    const starts = Array.from({ length: 14 }, (_, i) => midnight(10, 19 + i));
    const buckets = starts.map((start) => ({ start, down: 1, up: 0 }));
    const r = { bucket_secs: DAY, buckets, streams: [{ app: "a", name: "A", down: starts.map(() => 1), up: starts.map(() => 0) }] };
    const days = pastOf(r, { now: midnight(12, 23), offset: HOUR, whole: true })!;
    assert.deepEqual(days.steps.map((s) => s.at), starts);
    assert.deepEqual(days.steps.map((s) => s.until), [...starts.slice(1), midnight(11, 2)]);
    const weeks = pastOf(r, { now: midnight(12, 23), offset: HOUR, whole: true, step: 7 * DAY })!;
    assert.deepEqual(weeks.steps.map((s) => [s.at, s.until]), [[midnight(10, 19), midnight(10, 26)], [midnight(10, 26), midnight(11, 2)]]);
  } finally {
    process.env.TZ = "UTC";
  }
});
