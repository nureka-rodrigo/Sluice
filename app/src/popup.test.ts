import assert from "node:assert/strict";
import { test } from "node:test";
import { popupTotals, popupWords } from "./popup.ts";
import type { AppStat } from "./types";

const app = (down_bps: number, up_bps: number): AppStat => ({
  app: "c:\\a.exe",
  name: "A",
  pids: [],
  rate: { down_bps, up_bps },
  total: { up: 0, down: 0 },
});

test("the popup adds every app's speed, not only the three it lists", () => {
  assert.deepEqual(popupTotals([]), { down: 0, up: 0 });
  assert.deepEqual(popupTotals([app(1, 2), app(3, 4), app(5, 6), app(7, 8)]), { down: 16, up: 20 });
});

test("without a service the popup says why", () => {
  assert.equal(popupWords({ state: "not_running" }), "Service not running");
  const old = { state: "version_mismatch" as const, daemon_version: "1", daemon_protocol: 1, client_version: "2", client_protocol: 2 };
  assert.equal(popupWords(old), "Service needs an update");
});
