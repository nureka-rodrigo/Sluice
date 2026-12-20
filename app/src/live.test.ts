import { test } from "node:test";
import assert from "node:assert/strict";
import { appsLine, avatarLetter, axisRate, connectionsCard, formatAxisTime, formatClockSeconds, LIVE_DELAY_S, LIVE_SPAN_S, liveRange, followRange, carryOver, blend, peakLine, topApps, trackClock, withAlpha, yScale } from "./live.ts";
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

/** True when `step` is m x 10^n with m in 1, 2, 2.5 or 5. */
function isNiceStep(step: number): boolean {
  const pow = 10 ** Math.floor(Math.log10(step));
  const m = Math.round((step / pow) * 1000) / 1000;
  return [1, 2, 2.5, 5].includes(m);
}

function assertScale(max: number) {
  const { top, step } = yScale(max);
  assert.ok(top >= max, `top ${top} covers ${max}`);
  const steps = top / step;
  assert.ok(Number.isInteger(steps) && steps >= 3 && steps <= 5, `${steps} steps for ${max}`);
  assert.ok(isNiceStep(step), `step ${step} is nice for ${max}`);
}

test("yScale picks a nice step with 3 to 5 steps just above the peak", () => {
  assert.deepEqual(yScale(61_400_000), { top: 80_000_000, step: 20_000_000 });
  assert.deepEqual(yScale(1_000_000), { top: 1_250_000, step: 250_000 });
  assert.deepEqual(yScale(45_000), { top: 50_000, step: 10_000 });
  assert.deepEqual(yScale(2.1e9), { top: 2.5e9, step: 5e8 });
});

test("yScale falls back to 8 Kbps when there is no traffic", () => {
  assert.deepEqual(yScale(0), { top: 8000, step: 2000 });
  assert.deepEqual(yScale(-5), { top: 8000, step: 2000 });
  assert.deepEqual(yScale(NaN), { top: 8000, step: 2000 });
});

test("yScale holds its invariants across the range", () => {
  for (const max of [3_000, 999_999, 7.3e8]) assertScale(max);
  for (let i = 0; i < 200; i++) assertScale(10 ** (2 + Math.random() * 9));
});

test("axisRate labels a tick in bits per second, without a trailing .0", () => {
  assert.equal(axisRate(60_000_000, 80_000_000), "60 Mbps");
  assert.equal(axisRate(0, 80_000_000), "0 Mbps");
  assert.equal(axisRate(250_000, 1_250_000), "250 Kbps");
  assert.equal(axisRate(1_250_000, 1_250_000), "1.25 Mbps");
  assert.equal(axisRate(2_500_000, 12_500_000), "2.5 Mbps");
  assert.equal(axisRate(2e9, 2.5e9), "2 Gbps");
});

test("formatClockSeconds is local HH:MM:SS", () => {
  assert.equal(formatClockSeconds(new Date(2026, 11, 17, 9, 5, 7).getTime() / 1000), "09:05:07");
});

test("appsLine is singular for one app", () => {
  assert.equal(appsLine(1), "across 1 app");
  assert.equal(appsLine(2), "across 2 apps");
  assert.equal(appsLine(12), "across 12 apps");
});

test("connectionsCard shows the total and the apps behind it", () => {
  assert.deepEqual(connectionsCard({ total: 42, apps: 6 }, true), { value: "42", note: "across 6 apps" });
  assert.deepEqual(connectionsCard({ total: 1, apps: 1 }, true), { value: "1", note: "across 1 app" });
});

test("connectionsCard shows a placeholder, not a 0, when nothing is counted", () => {
  assert.deepEqual(connectionsCard({ total: 0, apps: 0 }, true), { value: "—", note: "No open connections" });
  assert.deepEqual(connectionsCard({ total: 0, apps: 0 }, false), { value: "—", note: "Service not running" });
});

test("axis labels are times of day up to two days and dates beyond", () => {
  const unix = new Date(2026, 11, 18, 9, 5).getTime() / 1000;
  assert.equal(formatAxisTime(unix, 3600), "09:05");
  assert.equal(formatAxisTime(unix, 2 * 86400), "09:05");
  assert.equal(formatAxisTime(unix, 7 * 86400), "Dec 18");
});

test("peakLine follows the unit", () => {
  assert.equal(peakLine({ bps: 125_000, unix_ms: 0 }, "bytes").startsWith("Peak today 125 KB/s · "), true);
  assert.equal(peakLine({ bps: 125_000, unix_ms: 0 }).startsWith("Peak today 1.0 Mbps · "), true);
});

test("yScale in bytes falls back to 1 KB/s when there is no traffic, and otherwise matches bits", () => {
  assert.deepEqual(yScale(0, "bytes"), { top: 1000, step: 250 });
  assert.deepEqual(yScale(NaN, "bytes"), { top: 1000, step: 250 });
  assert.deepEqual(yScale(7_675_000, "bytes"), yScale(7_675_000, "bits"));
});

test("axisRate labels a tick in bytes per second", () => {
  assert.equal(axisRate(7_500_000, 10_000_000, "bytes"), "7.5 MB/s");
  assert.equal(axisRate(0, 10_000_000, "bytes"), "0 MB/s");
  assert.equal(axisRate(250, 1000, "bytes"), "250 B/s");
  assert.equal(axisRate(1_250_000, 1_250_000, "bytes"), "1.25 MB/s");
  assert.equal(axisRate(2e9, 2.5e9, "bytes"), "2 GB/s");
  assert.equal(axisRate(60_000_000, 80_000_000), "60 Mbps");
});

test("trackClock takes the first sample as it is and then only nudges", () => {
  const first = trackClock(null, 1000, 1000.2);
  assert.ok(Math.abs(first - (1000 - 1000.2 - LIVE_DELAY_S)) < 1e-9);
  // A sample 100 ms late moves the offset by a tenth of that, not all of it.
  const next = trackClock(first, 1001, 1001.3);
  assert.ok(Math.abs(next - first) < 0.02);
  // An offset that jumps by more than 2 s (the clocks disagree, or the service was away) resets it.
  assert.equal(trackClock(first, 1100, 1095), 1100 - 1095 - LIVE_DELAY_S);
});

test("liveRange is a fixed span that ends at the clock plus the offset", () => {
  const [lo, hi] = liveRange(2000, -1.5);
  assert.equal(hi, 1998.5);
  assert.equal(hi - lo, LIVE_SPAN_S);
  // The span does not grow with time, so the right edge moves and the left edge follows it.
  const [lo2, hi2] = liveRange(2010, -1.5);
  assert.equal(hi2 - hi, 10);
  assert.equal(lo2 - lo, 10);
  // Before any sample the edge still trails by the delay.
  assert.equal(liveRange(2000, null)[1], 2000 - LIVE_DELAY_S);
});

test("followRange keeps its span and ends a lag before the clock", () => {
  assert.deepEqual(followRange(1000, 300, 5), [695, 995]);
  const [a, b] = followRange(1010, 300, 5);
  assert.deepEqual([a, b], [705, 1005]);
});

test("carryOver starts known times at their old value and new ones at their own", () => {
  assert.deepEqual(carryOver([1, 2, 3], [10, 20, 30], [2, 3, 4], [25, 35, 45]), [20, 30, 45]);
  // Other times altogether: nothing to ease from.
  assert.deepEqual(carryOver([1, 2], [10, 20], [7, 8], [1, 2]), [1, 2]);
});

test("blend moves each value the given share of the way", () => {
  assert.deepEqual(blend([0, 10], [10, 20], 0), [0, 10]);
  assert.deepEqual(blend([0, 10], [10, 20], 0.5), [5, 15]);
  assert.deepEqual(blend([0, 10], [10, 20], 1), [10, 20]);
});
