import { test } from "node:test";
import assert from "node:assert/strict";
import {
  appsLine,
  avatarLetter,
  axisRate,
  easeTop,
  formatClockSeconds,
  holdOrder,
  holdScale,
  LIVE_DELAY_S,
  perByte,
  SHRINK_AFTER_MS,
  sumRates,
  topApps,
  trackClock,
  yScale,
} from "./live.ts";
import type { AppStat } from "./types";

const app = (name: string): AppStat => ({
  app: `C:\\${name}.exe`,
  name,
  pids: [1],
  rate: { up_bps: 0, down_bps: 0 },
  total: { up: 0, down: 0 },
});

test("the speeds of all apps add up", () => {
  const at = (up_bps: number, down_bps: number) => ({ ...app("a"), rate: { up_bps, down_bps } });
  assert.deepEqual(sumRates([at(1, 20), at(3, 40)]), { up_bps: 4, down_bps: 60 });
  assert.deepEqual(sumRates([]), { up_bps: 0, down_bps: 0 });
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

test("holdScale takes a higher scale at once and the idle scale as a floor", () => {
  const idle = holdScale(null, 0, "bits", 0);
  assert.deepEqual(idle.scale, { top: 8000, step: 2000 });
  assert.deepEqual(holdScale(null, 1000, "bits", 0).scale, idle.scale, "a trickle does not rescale");
  assert.deepEqual(holdScale(idle, 61_400_000, "bits", 10).scale, yScale(61_400_000));
});

test("holdScale steps down only after a lower scale has been wanted for a while", () => {
  const high = holdScale(null, 61_400_000, "bits", 0);
  const low = 1_000_000;
  const a = holdScale(high, low, "bits", 100);
  assert.deepEqual(a.scale, high.scale, "kept for now");
  assert.equal(a.since, 100);
  const b = holdScale(a, low, "bits", 100 + SHRINK_AFTER_MS - 1);
  assert.deepEqual(b.scale, high.scale, "still kept just before the time is up");
  const c = holdScale(b, low, "bits", 100 + SHRINK_AFTER_MS);
  assert.deepEqual(c.scale, yScale(low), "taken when the time is up");
  assert.equal(c.since, null);
});

test("holdScale forgets a lower scale that was wanted only for a moment", () => {
  const high = holdScale(null, 61_400_000, "bits", 0);
  const dip = holdScale(high, 1_000_000, "bits", 1000);
  const back = holdScale(dip, 61_400_000, "bits", 2000);
  assert.equal(back.since, null, "the wait starts over");
  const dipAgain = holdScale(back, 1_000_000, "bits", 2000 + SHRINK_AFTER_MS - 500);
  assert.deepEqual(dipAgain.scale, high.scale);
});

test("holdScale in bytes has its own idle scale", () => {
  assert.deepEqual(holdScale(null, 0, "bytes", 0).scale, { top: 1000, step: 250 });
});

test("easeTop starts at its target and then closes on it without overshooting", () => {
  assert.equal(easeTop(null, 100, 16), 100);
  let top = 50;
  for (let i = 0; i < 20; i++) {
    const next = easeTop(top, 100, 16);
    assert.ok(next > top && next <= 100, "moves up, never past the target");
    top = next;
  }
  assert.equal(easeTop(99.95, 100, 16), 100, "close enough is there");
  assert.equal(easeTop(100, 50, 0), 100, "no time, no move");
});

test("held rows keep their places while their numbers move", () => {
  const row = (app: string, down: number) => ({
    app,
    name: app,
    pids: [1],
    rate: { up_bps: 0, down_bps: down },
    total: { up: 0, down },
  });
  const shown = [row("a", 9), row("b", 5)];
  // b overtook a and c appeared: a and b stay put, c goes last.
  assert.deepEqual(holdOrder(shown, [row("b", 20), row("c", 7), row("a", 1)]), [row("a", 1), row("b", 20), row("c", 7)]);
  // An app that left the list keeps its row, so the ones below do not move up.
  assert.deepEqual(holdOrder(shown, [row("b", 5)]), [
    { ...row("a", 9), rate: { up_bps: 0, down_bps: 0 } },
    row("b", 5),
  ]);
});

test("an axis of amounts is in bytes, without the second", () => {
  assert.equal(axisRate(50e6, 50e6, "amount"), "50 MB");
  assert.equal(axisRate(1.25e9, 5e9, "amount"), "1.25 GB");
  assert.equal(axisRate(0, 2e9, "amount"), "0 GB");
  assert.deepEqual(yScale(4.2e9, "amount"), yScale(4.2e9, "bytes"));
  assert.deepEqual([perByte("bits"), perByte("bytes"), perByte("amount")], [8, 1, 1]);
});
