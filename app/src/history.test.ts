import { test } from "node:test";
import assert from "node:assert/strict";
import { HISTORY_LEN, pushSnapshot, sparklinePoints } from "./history.ts";
import type { AppStat, Snapshot } from "./types.ts";

function app(id: string, up: number, down: number): AppStat {
  return { app: id, name: id, pids: [1], rate: { up_bps: up, down_bps: down }, total: { up: 0, down: 0 } };
}

function snap(...apps: AppStat[]): Snapshot {
  const zero = { bps: 0, unix_ms: 0 };
  return {
    unix_ms: 0,
    apps,
    peak_today: { down: zero, up: zero },
    session_total: { up: 0, down: 0 },
    daemon: { mem_bytes: 0, cpu_pct: 0 },
  };
}

test("keeps last 60", () => {
  let hist = new Map<string, number[]>();
  for (let i = 1; i <= 61; i++) hist = pushSnapshot(hist, snap(app("a", 0, i)));
  const samples = hist.get("a")!;
  assert.equal(HISTORY_LEN, 60);
  assert.equal(samples.length, 60);
  assert.equal(samples[0], 2);
  assert.equal(samples[59], 61);
});

test("drops absent apps", () => {
  let hist = pushSnapshot(new Map(), snap(app("a", 1, 1), app("b", 1, 1)));
  hist = pushSnapshot(hist, snap(app("b", 2, 2)));
  assert.deepEqual([...hist.keys()], ["b"]);
  assert.deepEqual(hist.get("b"), [2, 4]);
});

test("sums up and down", () => {
  const hist = pushSnapshot(new Map(), snap(app("a", 300, 1200)));
  assert.deepEqual(hist.get("a"), [1500]);
});

test("returns a new map and leaves the input alone", () => {
  const before = pushSnapshot(new Map(), snap(app("a", 1, 0)));
  const after = pushSnapshot(before, snap(app("a", 2, 0)));
  assert.notEqual(after, before);
  assert.deepEqual(before.get("a"), [1]);
  assert.deepEqual(after.get("a"), [1, 2]);
});

test("points for [0, 5, 10] in 20×10", () => {
  assert.equal(sparklinePoints([0, 5, 10], 20, 10), "0,10 10,5 20,0");
});

test("all zeros flat", () => {
  assert.equal(sparklinePoints([0, 0, 0], 20, 10), "0,10 10,10 20,10");
});

test("empty gives empty string", () => {
  assert.equal(sparklinePoints([], 20, 10), "");
});
