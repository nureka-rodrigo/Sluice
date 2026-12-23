import { test } from "node:test";
import assert from "node:assert/strict";
import { LIVE_DELAY_S } from "../live.ts";
import type { Snapshot } from "../types";
import { DRY, fill, flowing, KEPT, moment, moved, pour, reader, type Water } from "./streams.ts";

const snap = (s: number, apps: Record<string, [down: number, up: number]>): Snapshot => ({
  unix_ms: s * 1000,
  apps: Object.entries(apps).map(([app, [down, up]]) => ({
    app,
    name: app.toUpperCase(),
    pids: [],
    rate: { up_bps: up, down_bps: down },
    total: { up: 0, down: 0 },
  })),
  peak_today: { down: { bps: 0, unix_ms: 0 }, up: { bps: 0, unix_ms: 0 } },
  session_total: { up: 0, down: 0 },
  daemon: { mem_bytes: 0, cpu_pct: 0 },
  connections: { total: 0, apps: 0 },
});
const stream = (w: Water, app: string) => w.streams.find((s) => s.app === app)!;

test("each second adds a value to every stream, and an app that is new or quiet has none", () => {
  let w = pour(DRY, snap(10, { a: [100, 10] }));
  w = pour(w, snap(11, { a: [200, 20], b: [5, 0] }));
  w = pour(w, snap(12, { b: [6, 0] }));
  assert.deepEqual(w.at, [10, 11, 12]);
  assert.deepEqual(stream(w, "a").down, [100, 200, 0]);
  assert.deepEqual(stream(w, "b").down, [0, 5, 6]);
  assert.equal(stream(w, "b").name, "B");
});

test("a second that was seen already changes nothing", () => {
  const w = pour(DRY, snap(10, { a: [1, 1] }));
  assert.equal(pour(w, snap(10, { a: [9, 9] })), w);
});

test("when the clock is set back, the seconds after that moment go", () => {
  let w: Water = DRY;
  for (let s = 100; s < 105; s++) w = pour(w, snap(s, { a: [s, 0] }));
  w = pour(w, snap(102.5, { a: [7, 0] }));
  assert.deepEqual(w.at, [100, 101, 102, 102.5]);
  assert.deepEqual(stream(w, "a").down, [100, 101, 102, 7]);
  w = pour(w, snap(5, { b: [1, 0] }));
  assert.deepEqual(w.at, [5], "by hours, as when Windows corrects it after a start");
  assert.deepEqual(w.streams.map((s) => s.app), ["b"]);
});

test("the oldest seconds go, and with them an app that has long been quiet", () => {
  let w = pour(DRY, snap(0, { gone: [1, 0], a: [1, 0] }));
  for (let s = 1; s <= KEPT; s++) w = pour(w, snap(s, { a: [1, 0] }));
  assert.equal(w.at.length, KEPT);
  assert.equal(w.at[0], 1);
  assert.deepEqual(w.streams.map((s) => s.app), ["a"]);
});

test("time without an answer is dry, not a slope between the two ends", () => {
  let w = pour(DRY, snap(10, { a: [100, 0] }));
  w = pour(w, snap(20, { a: [100, 0] }));
  const at = reader(w.at, stream(w, "a").down);
  assert.equal(at(15), 0);
  assert.equal(at(20), 100);
});

test("the service's own minutes come in front of what the window saw, and replace what both know", () => {
  let w = pour(DRY, snap(100, { a: [1, 1] }));
  w = pour(w, snap(101, { a: [2, 2] }));
  w = fill(w, {
    at: [98_000, 99_000, 100_000],
    apps: [
      { app: "a", name: "A", up: [7, 8, 9], down: [70, 80, 90] },
      { app: "c", name: "C", up: [0, 0, 0], down: [3, 0, 0] },
    ],
  });
  assert.deepEqual(w.at, [98, 99, 100, 101]);
  assert.deepEqual(stream(w, "a").down, [70, 80, 90, 2]);
  assert.deepEqual(stream(w, "c").down, [3, 0, 0, 0]);
});

test("after a restart of the service, what the window saw before it stays", () => {
  let w: Water = DRY;
  for (let s = 100; s < 110; s++) w = pour(w, snap(s, { a: [s, 0] }));
  w = fill(w, { at: [130_000, 131_000], apps: [{ app: "a", name: "A", up: [0, 0], down: [1, 2] }] });
  assert.equal(w.at[0], 100);
  assert.equal(stream(w, "a").down[0], 100);
  assert.equal(reader(w.at, stream(w, "a").down)(120), 0);
  assert.equal(fill(w, { at: [], apps: [] }), w);
});

test("between the seconds a value runs smoothly and never past them", () => {
  const at = [0, 1, 2, 3, 4];
  const v = [0, 0, 100, 100, 20];
  const read = reader(at, v);
  at.forEach((t, i) => assert.equal(read(t), v[i]));
  for (let t = 0; t <= 4; t += 0.05) assert.ok(read(t) >= 0 && read(t) <= 100, `${t}: ${read(t)}`);
  for (let t = 1; t < 2; t += 0.1) assert.ok(read(t + 0.1) >= read(t), "rises all the way");
  assert.equal(read(2.5), 100);
});

test("before the first second there is nothing, and the last one holds until an answer is overdue", () => {
  const read = reader([10, 11], [5, 8]);
  assert.equal(read(9), 0);
  assert.equal(read(11.7), 8);
  assert.equal(read(15), 0, "the service has stopped answering");
  assert.equal(reader([0, 3600], [5, 8], 3600)(7000), 8, "an hour holds for an hour");
  assert.equal(reader([], [])(3), 0);
  assert.equal(reader([10], [5])(10.5), 5);
});

test("water runs half way between two seconds through the middle of both, and never past either", () => {
  const at = [0, 1, 2, 3, 4, 5, 6];
  const v = [0, 0, 100, 20, 60, 60, 60];
  const read = flowing(at, v);
  for (let i = 0; i < 6; i++) assert.equal(read(i + 0.5), (v[i] + v[i + 1]) / 2);
  for (let t = 0; t <= 6; t += 0.05) {
    const near = v.slice(Math.max(0, Math.round(t) - 1), Math.round(t) + 2);
    assert.ok(read(t) >= Math.min(...near) - 1e-9 && read(t) <= Math.max(...near) + 1e-9, `${t}: ${read(t)}`);
  }
});

test("water has no corners, whatever was measured", () => {
  const at = [0, 1, 2, 3, 4, 5, 6, 7];
  const read = flowing(at, [10, 10, 100, 0, 0, 80, 90, 20]);
  const step = 0.01;
  for (let t = 0.5; t < 6.5; t += step) {
    const [before, after] = [read(t) - read(t - step), read(t + step) - read(t)];
    assert.ok(Math.abs(after - before) / step < 3, `${t}: the slope jumps by ${(after - before) / step}`);
  }
});

test("a burst of one second is lower and longer on the water, with as much in it", () => {
  const read = flowing([0, 1, 2, 3, 4], [0, 0, 100, 0, 0]);
  assert.equal(read(2), 75);
  let sum = 0;
  for (let t = 0.005; t < 4; t += 0.01) sum += read(t) * 0.01;
  assert.ok(Math.abs(sum - 100) < 0.01, `${sum}`);
  assert.equal(flowing([0, 1, 2, 3], [0, 100, 100, 0])(1.5), 100, "one of two seconds reaches its height");
});

test("water that is in sight stays as it is when the next second comes in, even a little late", () => {
  const [at, v] = [[0, 1, 2, 3, 4], [50, 10, 100, 0, 80]];
  const [before, after] = [flowing(at.slice(0, 4), v.slice(0, 4)), flowing(at, v)];
  const edge = at[4] + 0.25 - LIVE_DELAY_S;
  for (let t = 0; t <= edge; t += 0.05) assert.equal(before(t), after(t), `at ${t.toFixed(2)} of ${edge}`);
});

test("water stops where nobody knows about the time after", () => {
  const read = flowing([10, 11, 300, 301], [80, 0, 0, 40]);
  assert.equal(read(9.9), 0);
  assert.equal(read(11.5), 0, "it does not trickle on into the gap");
  assert.equal(read(150), 0);
  assert.equal(read(299.5), 0);
  assert.equal(read(301.6), 40, "the last one holds");
  assert.equal(read(305), 0, "until an answer is overdue");
  assert.equal(flowing([10], [5])(10.5), 5);
  assert.equal(flowing([], [])(3), 0);
});

test("what an app moved in a stretch of time", () => {
  let w = pour(DRY, snap(10, { a: [100, 10], b: [1, 1] }));
  w = pour(w, snap(11, { a: [200, 20], b: [1, 1] }));
  w = pour(w, snap(12, { a: [300, 30], b: [1, 1] }));
  assert.equal(moved(w.at, stream(w, "a"), 10.5), 200 + 20 + 300 + 30);
});

test("apps go by plain names in a moment", () => {
  const w = { at: [1], streams: [{ app: "c:\\windows\\system32\\svchost.exe", name: "Host Process", up: [1], down: [1] }] };
  assert.equal(moment(w, 1)!.apps[0].name, "Windows services");
});

test("a moment has the values as they were measured, busiest app first and silent ones left out", () => {
  let w = pour(DRY, snap(10, { a: [1, 0], b: [100, 10], c: [5, 5] }));
  w = pour(w, snap(11, { a: [300, 30], b: [2, 1] }));
  assert.deepEqual(moment(w, 11.4), {
    at: 11,
    down: 302,
    up: 31,
    apps: [
      { app: "a", name: "A", down: 300, up: 30 },
      { app: "b", name: "B", down: 2, up: 1 },
    ],
  });
  assert.equal(moment(w, 10.2)!.apps[0].app, "b");
  assert.equal(moment(w, 5), null, "nobody measured then");
  assert.equal(moment(DRY, 5), null);
});
