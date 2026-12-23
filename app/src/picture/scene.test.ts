import { test } from "node:test";
import assert from "node:assert/strict";
import { liveScene, pastScene, secondsScene } from "./scene.ts";
import { pastOf } from "./past.ts";
import type { Water } from "./streams.ts";

const NOW = new Date(2026, 11, 18, 15, 42);
const nowS = NOW.getTime() / 1000;
const water: Water = {
  at: Array.from({ length: 100 }, (_, i) => nowS - 99 + i),
  streams: [{ app: "a.exe", name: "A", down: new Array(100).fill(1000), up: new Array(100).fill(10) }],
};

test("a live picture counts back from now", () => {
  const scene = liveScene(water, 75);
  assert.deepEqual(scene.marks(nowS - 75, nowS).map((m) => m.text), ["now", "15 s ago", "30 s ago", "45 s ago", "60 s ago"]);
  assert.equal(scene.fixed, null);
  assert.equal(scene.unit, "speed");
  assert.equal(scene.read(nowS)!.down, 1000);
  assert.deepEqual(scene.bars("a.exe"), { down: 1000, up: 10 });
  assert.deepEqual(scene.bars("b.exe"), { down: 0, up: 0 });
  const long = liveScene(water, 300);
  assert.deepEqual(long.marks(nowS - 300, nowS).map((m) => m.text), ["now", "1 min ago", "2 min ago", "3 min ago", "4 min ago"]);
});

test("a stretch of seconds stands still and knows nothing beyond its ends", () => {
  const scene = secondsScene(water, nowS - 60, nowS - 30);
  assert.deepEqual(scene.fixed, { from: nowS - 60, to: nowS - 30 });
  assert.ok(scene.water.at[0] <= nowS - 60 && scene.water.at[0] >= nowS - 62);
  assert.ok(scene.water.at.at(-1)! >= nowS - 30 && scene.water.at.at(-1)! <= nowS - 28);
  assert.equal(scene.when(scene.read(nowS - 45)!), "15:41:15");
});

test("a stretch that runs up to now stays the same picture as time goes on", () => {
  const later: Water = { at: [...water.at, nowS + 1], streams: water.streams.map((s) => ({ ...s, down: [...s.down, 1000], up: [...s.up, 10] })) };
  const [one, next] = [secondsScene(water, nowS - 60, null), secondsScene(later, nowS - 60, null)];
  assert.deepEqual(next.fixed, { from: nowS - 60, to: nowS + 1 });
  assert.equal(one.key, next.key);
  assert.notEqual(one.key, secondsScene(water, nowS - 60, nowS).key);
});

test("a picture of the past shows amounts, and says what they are for", () => {
  const start = new Date(2026, 11, 18, 15, 0).getTime() / 1000;
  const minutes = Array.from({ length: 10 }, (_, i) => i);
  const past = pastOf(
    {
      bucket_secs: 60,
      buckets: minutes.map((i) => ({ start: start + 60 * i, down: 100, up: 20 })),
      streams: [{ app: "a.exe", name: "A", down: minutes.map(() => 100), up: minutes.map(() => 20) }],
    },
    { now: nowS, offset: 0, whole: true },
  )!;
  const scene = pastScene("1h", past, new Map([["www.example.com", { down: 7, up: 1 }]]), NOW);
  assert.deepEqual([scene.unit, scene.each, scene.step], ["amount", "per minute", 60]);
  assert.deepEqual(scene.fixed, { from: start, to: start + 600 });
  const read = scene.read(start + 150)!;
  assert.deepEqual([scene.when(read), read.down, read.up], ["15:02", 100, 20]);
  // The bars belong to the rows beside them, whatever those are.
  assert.deepEqual(scene.bars("www.example.com"), { down: 7, up: 1 });
});
