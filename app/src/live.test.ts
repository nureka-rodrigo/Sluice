import { test } from "node:test";
import assert from "node:assert/strict";
import { avatarLetter, formatClockSeconds, niceCeil, peakLine, topApps, withAlpha } from "./live.ts";
import type { AppStat } from "./types";

const app = (name: string): AppStat => ({
  app: `C:\\${name}.exe`,
  name,
  pids: [1],
  rate: { up_bps: 0, down_bps: 0 },
  total: { up: 0, down: 0 },
});

test("peakLine says so when there has been no traffic", () => {
  assert.equal(peakLine({ bps: 0, unix_ms: 0 }), "No traffic yet today");
});

test("peakLine shows the peak in bits and the local time", () => {
  const unix_ms = new Date(2026, 11, 17, 18, 40).getTime();
  assert.equal(peakLine({ bps: 26_500_000, unix_ms }), "Peak today 212 Mbps · 18:40");
});

test("topApps keeps the first n in order", () => {
  const seven = ["a", "b", "c", "d", "e", "f", "g"].map(app);
  const top = topApps(seven, 5);
  assert.equal(top.length, 5);
  assert.deepEqual(top.map((a) => a.name), ["a", "b", "c", "d", "e"]);
  assert.equal(topApps(seven.slice(0, 2), 5).length, 2);
});

test("avatarLetter is the first letter or digit, upper-cased", () => {
  assert.equal(avatarLetter("steam"), "S");
  assert.equal(avatarLetter("7-Zip"), "7");
  assert.equal(avatarLetter("  chrome"), "C");
  assert.equal(avatarLetter("·eclipse"), "E");
  assert.equal(avatarLetter(""), "?");
  assert.equal(avatarLetter("·"), "?");
});

test("withAlpha turns a hex colour into rgba", () => {
  assert.equal(withAlpha("#7db5ff", 0.2), "rgba(125, 181, 255, 0.2)");
  assert.equal(withAlpha(" #1B5FB0 ", 0.5), "rgba(27, 95, 176, 0.5)");
  assert.equal(withAlpha("red", 0.2), "red");
});

test("niceCeil rounds up to a 1, 2, 2.5, 5 or 10 step", () => {
  assert.equal(niceCeil(46_000_000), 50_000_000);
  assert.equal(niceCeil(50_000_000), 50_000_000);
  assert.equal(niceCeil(51), 100);
  assert.equal(niceCeil(1_200_000), 2_000_000);
  assert.equal(niceCeil(2_100), 2_500);
  assert.equal(niceCeil(0), 1);
});

test("formatClockSeconds is local HH:MM:SS", () => {
  assert.equal(formatClockSeconds(new Date(2026, 11, 17, 9, 5, 7).getTime() / 1000), "09:05:07");
});
