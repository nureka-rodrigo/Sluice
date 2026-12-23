import { test } from "node:test";
import assert from "node:assert/strict";
import type { WholeLimit } from "./types";
import { NO_LIMIT, SHUT } from "./gateRules.ts";
import { chosen, differs, draftOf, inUnit, marksFor, overnight, plateOf, pull, refusals, sentence, settle, step, typeCap, type Draft } from "./limitDraft.ts";

const MBPS = 125_000;
const whole = (l: Partial<WholeLimit>): WholeLimit => ({ ...NO_LIMIT, ...l });
const NIGHT = { from: 22 * 60, to: 6 * 60, days: 127 };
const FREE = draftOf(NO_LIMIT, "bits");

test("an app without a limit starts open, with times and an amount ready to be used", () => {
  assert.equal(FREE.hold, "none");
  assert.equal(FREE.capText, "");
  assert.deepEqual([FREE.timed, FREE.from, FREE.to, FREE.days], [false, "22:00", "06:00", 127]);
  assert.deepEqual([FREE.metered, FREE.amount, FREE.period], [false, "5", "day"]);
  assert.deepEqual(chosen(FREE), whole({}));
});

test("the editor starts with all that the limit says", () => {
  const r = whole({ blocked: true, up_bps: 4 * MBPS, schedule: { from: 540, to: 1020, days: 31 }, quota: { bytes: 20e9, period: "month" } });
  const d = draftOf(r, "bits");
  assert.deepEqual([d.hold, d.capText, d.timed, d.from, d.to, d.days], ["block", "4", true, "09:00", "17:00", 31]);
  assert.deepEqual([d.metered, d.amount, d.period], [true, "20", "month"]);
  assert.deepEqual(chosen(d), r);
  assert.equal(draftOf(whole({ up_bps: 500_000 }), "bytes").capText, "0.5");
});

test("a cap that is not a round number stays as it is when something else is changed", () => {
  const r = whole({ up_bps: 123_456 });
  const d = draftOf(r, "bits");
  assert.equal(differs(d, r), false);
  assert.equal(chosen({ ...d, timed: true })?.up_bps, 123_456);
});

test("an amount with more digits than its field shows stays as it is too", () => {
  const r = whole({ blocked: true, quota: { bytes: 5_000_400_000, period: "day" } });
  const d = draftOf(r, "bits");
  assert.equal(d.amount, "5");
  assert.equal(differs(d, r), false);
  assert.equal(chosen({ ...d, period: "month" })?.quota?.bytes, 5_000_400_000);
  assert.equal(chosen({ ...d, amount: "5.0" })?.quota?.bytes, 5e9);
});

test("a change of unit leaves the cap alone and what was typed in place", () => {
  const four = typeCap(FREE, "4", "bits");
  assert.deepEqual([inUnit(four, "bytes").capText, inUnit(four, "bytes").cap], ["0.5", 4 * MBPS]);
  assert.equal(inUnit(typeCap(four, "x", "bits"), "bytes").capText, "x");
});

test("nothing differs until something is chosen, and again once it is taken back", () => {
  const r = whole({ up_bps: 4 * MBPS });
  const d = draftOf(r, "bits");
  assert.equal(differs(d, r), false);
  assert.equal(differs(typeCap(d, "5", "bits"), r), true);
  assert.equal(differs(typeCap(typeCap(d, "5", "bits"), "4.0", "bits"), r), false);
  assert.equal(differs({ ...d, timed: true }, r), true);
  // Hours that are not used are no change.
  assert.equal(differs({ ...d, from: "20:00" }, r), false);
  assert.equal(differs(typeCap(d, "x", "bits"), r), true, "what cannot be saved is still a change");
  assert.equal(differs({ ...FREE, timed: true }, NO_LIMIT), false, "times without a limit limit nothing");
});

test("pulling the plate picks no limit, a round cap or a block", () => {
  const cap = pull(FREE, 0.5, "bits");
  assert.equal(cap.hold, "cap");
  assert.equal(chosen(cap)!.up_bps, cap.cap);
  assert.equal(cap.capText, String(cap.cap! / MBPS));
  assert.equal(pull(cap, 0.01, "bits").hold, "none");
  const block = pull(cap, 0.99, "bits");
  assert.equal(block.hold, "block");
  assert.equal(chosen(block)!.up_bps, cap.cap, "the cap is there again once it is unblocked");
  assert.deepEqual(chosen(pull(block, 0, "bits")), whole({}));
});

test("the caps that a plate passed on its way to a block were not chosen", () => {
  const four = typeCap(FREE, "4", "bits");
  // Dragged down bit by bit, and held at a cap in between.
  let d = four;
  for (const depth of [0.6, 0.8, 0.9]) d = settle(pull(d, depth, "bits"), four);
  assert.equal(d.hold, "cap");
  assert.notEqual(chosen(d)!.up_bps, four.cap, "a cap that it stops at is chosen");
  d = settle(pull(d, 1, "bits"), four);
  assert.deepEqual([d.hold, chosen(d)!.up_bps, d.capText], ["block", four.cap, "4"]);
  // With the keyboard, and on an app that had no cap.
  const shut = settle(step(FREE, 100, "bits"), FREE);
  assert.deepEqual(chosen(shut), whole({ blocked: true }));
});

test("the plate is where the limit is, and stays there while a cap is being typed", () => {
  assert.equal(plateOf(FREE), 0);
  assert.equal(plateOf(pull(FREE, 1, "bits")), SHUT);
  const four = typeCap(FREE, "4", "bits");
  assert.ok(plateOf(four) > 0 && plateOf(four) < SHUT);
  assert.equal(plateOf(typeCap(four, "", "bits")), plateOf(four));
  assert.equal(plateOf(typeCap(four, "4.", "bits")), plateOf(four));
});

test("typing a cap turns it on, and an empty field on an open gate does nothing", () => {
  assert.deepEqual([typeCap(FREE, "2.5", "bits").hold, typeCap(FREE, "2.5", "bits").cap], ["cap", 2.5 * MBPS]);
  assert.equal(typeCap(FREE, "", "bits").hold, "none");
  assert.equal(chosen(typeCap(FREE, "many", "bits")), null);
});

test("only what is in use can be wrong", () => {
  const cap = typeCap(FREE, "x", "bits");
  assert.equal(refusals(cap, "bits").cap, "Type a number.");
  assert.deepEqual(refusals({ ...cap, hold: "none" }, "bits"), { cap: null, times: null, amount: null });
  const times: Draft = { ...typeCap(FREE, "4", "bits"), timed: true, days: 0, metered: true, amount: "0" };
  assert.equal(refusals(times, "bits").times, "Choose at least one day.");
  assert.match(refusals(times, "bits").amount!, /at least 0.001 GB/);
  assert.equal(chosen(times), null);
  assert.deepEqual(refusals({ ...times, timed: false, metered: false }, "bits"), { cap: null, times: null, amount: null });
  // A blocked app's cap is not asked for, so a half typed one is dropped and not refused.
  assert.deepEqual(chosen({ ...cap, hold: "block" }), whole({ blocked: true }));
});

test("the arrow keys go through round caps, from no limit to a block", () => {
  const seen: string[] = [];
  let d = FREE;
  for (let i = 0; i < 40 && d.hold !== "block"; i++) {
    d = step(d, 1, "bits");
    if (d.hold === "cap") seen.push(d.capText);
  }
  assert.equal(d.hold, "block");
  assert.deepEqual(seen, ["1000", "500", "200", "100", "50", "20", "10", "5", "2", "1", "0.5", "0.2", "0.1", "0.064"]);
  assert.equal(step(d, 1, "bits"), d, "there is nothing below a block");
  // Back up, a blocked app gets the lowest cap first.
  assert.equal(step(d, -1, "bits").capText, "0.064");
  assert.equal(step(typeCap(FREE, "4", "bits"), -1, "bits").capText, "5");
  assert.equal(step(typeCap(FREE, "4", "bits"), 1, "bits").capText, "2");
  assert.equal(step(typeCap(FREE, "1000", "bits"), -1, "bits").hold, "none");
  assert.equal(step(typeCap(FREE, "4", "bits"), 3, "bits").capText, "0.5");
  assert.equal(step(typeCap(FREE, "0.05", "bytes"), 1, "bytes").capText, "0.02");
});

test("the marks beside the gate run from no limit to a block, in the unit people read", () => {
  assert.deepEqual(marksFor("bits").map((m) => m.text), ["No limit", "100 Mbps", "10 Mbps", "1 Mbps", "100 Kbps", "Block"]);
  assert.deepEqual(marksFor("bytes").map((m) => m.text), ["No limit", "10 MB/s", "1 MB/s", "100 KB/s", "10 KB/s", "Block"]);
  const depths = marksFor("bits").map((m) => m.depth);
  assert.deepEqual([...depths].sort((a, b) => a - b), depths);
  // Each is far enough from the next for a line of text.
  for (let i = 1; i < depths.length; i++) assert.ok(depths[i] - depths[i - 1] > 0.09, `${depths}`);
  for (const m of marksFor("bits")) assert.equal(plateOf(pull(FREE, m.depth, "bits")), m.depth, m.text);
});

test("one sentence says what saving does", () => {
  const says = (l: Partial<WholeLimit>) => sentence(whole(l), "bits");
  assert.equal(says({}), "Remove the limit");
  assert.equal(says({ blocked: true }), "Block");
  assert.equal(says({ blocked: true, up_bps: 4 * MBPS, schedule: NIGHT }), "Block from 22:00 to 06:00, every day");
  assert.equal(says({ up_bps: 4 * MBPS }), "Cap uploads at 4 Mbps");
  assert.equal(says({ up_bps: 4 * MBPS, quota: { bytes: 5e9, period: "month" } }), "Cap uploads at 4 Mbps after 5 GB a month");
});

test("a time that runs past midnight says so, and one that ends at midnight does not", () => {
  const at = (from: string, to: string) => ({ ...FREE, timed: true, from, to });
  assert.equal(overnight(at("22:00", "06:00")), true);
  assert.equal(overnight(at("17:00", "00:00")), false);
  assert.equal(overnight(at("09:00", "17:00")), false);
  assert.equal(overnight(at("", "06:00")), false, "half typed");
});
