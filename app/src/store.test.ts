import { test } from "node:test";
import assert from "node:assert/strict";
import { EMPTY, onSnapshot, onStatus, SERIES_LEN, seedSeries, type State } from "./store.ts";
import type { AppStat, Snapshot } from "./types.ts";

function app(id: string, up: number, down: number): AppStat {
  return { app: id, name: id, pids: [1], rate: { up_bps: up, down_bps: down }, total: { up: 0, down: 0 } };
}

function snap(unix_ms: number, ...apps: AppStat[]): Snapshot {
  return { ...EMPTY, unix_ms, apps };
}

const fresh = (): State => ({
  snap: EMPTY,
  status: null,
  series: { t: [], down: [], up: [] },
  spark: new Map(),
});

test("onSnapshot appends the summed rates in bits per second", () => {
  const s = onSnapshot(fresh(), snap(5_000, app("a", 10, 100), app("b", 20, 200)));
  assert.deepEqual(s.series, { t: [5], down: [2400], up: [240] });
  assert.equal(s.snap.unix_ms, 5_000);
  assert.deepEqual(s.spark.get("a"), [110]);
});

test("the series keeps at most SERIES_LEN points", () => {
  let s = fresh();
  for (let i = 0; i <= SERIES_LEN; i++) s = onSnapshot(s, snap(i * 1000, app("a", 0, i)));
  assert.equal(SERIES_LEN, 600);
  assert.equal(s.series.t.length, SERIES_LEN);
  assert.equal(s.series.down.length, SERIES_LEN);
  assert.equal(s.series.up.length, SERIES_LEN);
  // The oldest point (i = 0) was dropped.
  assert.equal(s.series.t[0], 1);
  assert.equal(s.series.down[0], 8);
});

test("onSnapshot does not change its input", () => {
  const before = fresh();
  onSnapshot(before, snap(1000, app("a", 1, 1)));
  assert.deepEqual(before.series, { t: [], down: [], up: [] });
  assert.equal(before.spark.size, 0);
});

test("a disconnect clears the current figures and keeps the chart", () => {
  let s = onSnapshot(fresh(), snap(1000, app("a", 1, 1)));
  s = onStatus(s, { state: "not_running" });
  assert.equal(s.snap, EMPTY);
  assert.deepEqual(s.series, { t: [1], down: [8], up: [8] });
  assert.equal(s.spark.size, 0);
  assert.deepEqual(s.status, { state: "not_running" });
});

test("a version mismatch does the same", () => {
  let s = onSnapshot(fresh(), snap(1000, app("a", 1, 1)));
  s = onStatus(s, { state: "version_mismatch", daemon_version: "1", client_version: "2" });
  assert.equal(s.snap, EMPTY);
  assert.equal(s.series.t.length, 1);
});

test("connecting keeps the data", () => {
  const before = onSnapshot(fresh(), snap(1000, app("a", 1, 1)));
  const after = onStatus(before, { state: "connected" });
  assert.equal(after.snap, before.snap);
  assert.equal(after.series, before.series);
  assert.equal(after.spark, before.spark);
  assert.deepEqual(after.status, { state: "connected" });
});

test("seedSeries puts whole recent buckets in front of the live samples, in bits per second", () => {
  const reply = {
    bucket_secs: 5,
    buckets: [
      { start: 100, up: 10, down: 50 },
      { start: 105, up: 0, down: 0 },
      // Still filling at nowS = 112: left to the live samples.
      { start: 110, up: 5, down: 5 },
    ],
  };
  const s = seedSeries(fresh(), reply, 112);
  assert.deepEqual(s.series.t, [102.5, 107.5]);
  assert.deepEqual(s.series.down, [80, 0]);
  assert.deepEqual(s.series.up, [16, 0]);
});

test("seedSeries stops where the live samples begin and keeps them", () => {
  const live = onSnapshot(fresh(), snap(108_000, app("a", 1, 1)));
  const reply = {
    bucket_secs: 5,
    buckets: [
      { start: 100, up: 0, down: 5 },
      { start: 105, up: 0, down: 5 },
    ],
  };
  const s = seedSeries(live, reply, 109);
  // The bucket 105 to 110 overlaps the first live sample at 108 and is dropped.
  assert.deepEqual(s.series.t, [102.5, 108]);
  assert.equal(s.series.down.length, 2);
  assert.equal(s.series.down[1], 8);
});

test("seedSeries ignores an empty or malformed reply and respects SERIES_LEN", () => {
  const s = fresh();
  assert.equal(seedSeries(s, { bucket_secs: 5, buckets: [] }, 100), s);
  assert.equal(seedSeries(s, { bucket_secs: 0, buckets: [{ start: 0, up: 1, down: 1 }] }, 100), s);
  const many = Array.from({ length: SERIES_LEN + 10 }, (_, i) => ({ start: i * 5, up: 0, down: 1 }));
  const big = seedSeries(s, { bucket_secs: 5, buckets: many }, 1e9);
  assert.equal(big.series.t.length, SERIES_LEN);
  assert.equal(big.series.t[big.series.t.length - 1], (SERIES_LEN + 9) * 5 + 2.5);
});

test("after a restart the service's history replaces the samples from before it", () => {
  let s = onSnapshot(fresh(), snap(103_000, app("a", 1, 1)));
  s = onStatus(s, { state: "not_running" });
  s = onStatus(s, { state: "connected" });
  s = onSnapshot(s, snap(116_000, app("a", 0, 2)));
  const reply = {
    bucket_secs: 5,
    buckets: [
      { start: 100, up: 0, down: 5 },
      // The service was down.
      { start: 105, up: 0, down: 0 },
      { start: 110, up: 0, down: 0 },
    ],
  };
  s = seedSeries(s, reply, 117);
  assert.deepEqual(s.series.t, [102.5, 107.5, 112.5, 116]);
  assert.deepEqual(s.series.down, [8, 0, 0, 16]);
  // Only once: a later seed keeps what is there.
  assert.deepEqual(seedSeries(s, reply, 118).series, s.series);
});

test("a reconnect with no history to offer keeps the samples from before it", () => {
  let s = onSnapshot(fresh(), snap(103_000, app("a", 1, 1)));
  s = onStatus(s, { state: "not_running" });
  s = onStatus(s, { state: "connected" });
  assert.equal(seedSeries(s, { bucket_secs: 5, buckets: [] }, 117), s);
});
