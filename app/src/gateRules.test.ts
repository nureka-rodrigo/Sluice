import { test } from "node:test";
import assert from "node:assert/strict";
import type { LimitStatus, WholeLimit } from "./types";
import { depthOf, drop, gateOf, movedTo, said, SHUT, told, wholeOf, type Limit } from "./gateRules.ts";

const MBPS = 125_000;
const rule = (r: Partial<LimitStatus>): LimitStatus => ({
  app: "a",
  name: "Chrome",
  blocked: false,
  up_bps: null,
  active: false,
  cap_active: false,
  ...r,
});
const NONE: Limit = { blocked: false, cap: null };

test("an app without a limit has its plate up", () => {
  const g = gateOf(true, undefined, null, "bits");
  assert.deepEqual([g.plate, g.outline, g.held, g.on], [0, null, false, false]);
  assert.equal(g.note, null);
});

test("a block and a cap that work are plates in the gate colour", () => {
  const block = gateOf(true, rule({ blocked: true, active: true }), null, "bits");
  assert.deepEqual([block.plate, block.held, block.on, block.note], [SHUT, true, true, "Blocked"]);
  const cap = gateOf(true, rule({ up_bps: 4 * MBPS, cap_active: true }), null, "bits");
  assert.ok(cap.plate! > 0 && cap.plate! < SHUT);
  assert.deepEqual([cap.held, cap.on, cap.note], [true, false, "Uploads capped at 4 Mbps"]);
  const both = gateOf(true, rule({ blocked: true, active: true, up_bps: 4 * MBPS, cap_active: true }), null, "bits");
  assert.equal(both.plate, SHUT, "the block is what counts");
});

test("a change that Windows has not confirmed is an outline, and the plate stays where it was", () => {
  const g = gateOf(true, undefined, { blocked: true, cap: null }, "bits");
  assert.deepEqual([g.plate, g.outline, g.on], [0, SHUT, false]);
  const up = gateOf(true, rule({ blocked: true, active: true }), NONE, "bits");
  assert.deepEqual([up.plate, up.outline, up.on], [SHUT, 0, true]);
});

test("a limit that waits for its hours or its amount is an outline only", () => {
  const schedule = { from: 22 * 60, to: 7 * 60, days: 127 };
  const g = gateOf(true, rule({ blocked: true, waiting: true, schedule }), null, "bits");
  assert.deepEqual([g.plate, g.outline, g.broken, g.on], [null, SHUT, false, true]);
  assert.match(g.note!, /^Off now\. On from 22:00 to 07:00/);
});

test("a limit that should be off by now and is still in force says so", () => {
  const schedule = { from: 22 * 60, to: 7 * 60, days: 127 };
  const g = gateOf(true, rule({ blocked: true, active: true, waiting: true, schedule }), null, "bits");
  assert.equal(g.plate, SHUT);
  assert.match(g.note!, /still in force/);
});

test("a limit that is set and does not work is a broken outline with the reason", () => {
  const g = gateOf(true, rule({ blocked: true }), null, "bits", "Windows Firewall is off.");
  assert.deepEqual([g.plate, g.outline, g.broken, g.on], [null, SHUT, true, false]);
  assert.equal(g.note, "Not blocked. Windows Firewall is off.");
  const cap = gateOf(true, rule({ up_bps: 4 * MBPS }), null, "bits");
  assert.equal(cap.broken, true);
  assert.equal(cap.note, "Not capped. The limit is not in effect.");
});

test("an app Sluice never limits has an opening and no plate", () => {
  const g = gateOf(false, undefined, null, "bits");
  assert.deepEqual([g.plate, g.outline], [null, null]);
});

test("the lower the plate, the lower the cap, and back again", () => {
  let last = 0;
  for (const bps of [100 * MBPS, 20 * MBPS, 4 * MBPS, MBPS, 32_000, 8_000]) {
    const depth = depthOf(bps);
    assert.ok(depth > last && depth < SHUT, `${bps}: ${depth}`);
    last = depth;
  }
});

test("letting go of the plate asks for what the label said", () => {
  assert.deepEqual(drop(0.02, NONE, "bits"), NONE);
  assert.deepEqual(drop(0.97, NONE, "bits"), { blocked: true, cap: null });
  const half = drop(0.5, NONE, "bits");
  assert.equal(half.blocked, false);
  assert.ok(half.cap! > 8_000 && half.cap! < 125_000_000);
  const capped: Limit = { blocked: false, cap: 4 * MBPS };
  assert.deepEqual(drop(0.02, capped, "bits"), NONE);
  assert.deepEqual(drop(0.97, capped, "bits"), { blocked: true, cap: 4 * MBPS }, "the cap is kept for later");
});

test("caps from a drag are round numbers", () => {
  for (let depth = 0.07; depth < 0.93; depth += 0.01) {
    const mbps = drop(depth, NONE, "bits").cap! / MBPS;
    assert.equal(Number(mbps.toPrecision(2)), mbps, `${mbps} Mbps`);
    const mb = drop(depth, NONE, "bytes").cap! / 1e6;
    assert.equal(Number(mb.toPrecision(2)), mb, `${mb} MB/s`);
  }
  assert.equal(drop(depthOf(4 * MBPS), NONE, "bits").cap, 4 * MBPS, "a round cap comes back as it was");
});

test("a blocked app's plate goes to a cap or all the way up in one move", () => {
  const blocked: Limit = { blocked: true, cap: 4 * MBPS };
  assert.deepEqual(drop(depthOf(10 * MBPS), blocked, "bits"), { blocked: false, cap: 10 * MBPS });
  assert.deepEqual(drop(0.01, blocked, "bits"), NONE);
  assert.deepEqual(drop(0.97, blocked, "bits"), blocked);
});

const NIGHT = { from: 22 * 60, to: 6 * 60, days: 127 };
const FIVE_GB = { bytes: 5e9, period: "day" } as const;
const whole = (l: Partial<WholeLimit>): WholeLimit => ({ blocked: false, up_bps: null, schedule: null, quota: null, ...l });

test("moving the plate keeps what the limit waits for, and lifting it leaves nothing to wait", () => {
  const all = wholeOf(rule({ blocked: true, up_bps: 4 * MBPS, schedule: NIGHT, quota: FIVE_GB }));
  assert.deepEqual(all, whole({ blocked: true, up_bps: 4 * MBPS, schedule: NIGHT, quota: FIVE_GB }));
  assert.deepEqual(movedTo(all, { blocked: false, cap: MBPS }), whole({ up_bps: MBPS, schedule: NIGHT, quota: FIVE_GB }));
  assert.deepEqual(movedTo(all, NONE), whole({}));
  assert.deepEqual(wholeOf(undefined), whole({}));
});

test("the words beside a plate in motion, and after the change", () => {
  const cap: Limit = { blocked: false, cap: 4 * MBPS };
  assert.equal(said(NONE, { blocked: true, cap: null }, "bits"), "Block");
  assert.equal(said(NONE, cap, "bits"), "Cap uploads at 4 Mbps");
  assert.equal(said(cap, NONE, "bits"), "Remove the cap");
  assert.equal(said(cap, cap, "bits"), "Uploads capped at 4 Mbps");
  assert.equal(said({ blocked: true, cap: null }, NONE, "bits"), "Unblock");
  assert.equal(said({ blocked: true, cap: null }, { blocked: true, cap: null }, "bits"), "Blocked");
  assert.equal(said({ blocked: true, cap: null }, cap, "bits"), "Cap uploads at 4 Mbps", "a blocked app dragged up to a cap");
  assert.equal(said({ blocked: true, cap: cap.cap }, cap, "bits"), "Cap uploads at 4 Mbps", "the cap it had before it was blocked");
  assert.equal(said(NONE, NONE, "bits"), "No limit");
  assert.equal(said(NONE, cap, "bytes"), "Cap uploads at 500 KB/s");
});

test("the message after a change says what holds now, and when", () => {
  const [none, blocked, cap] = [whole({}), whole({ blocked: true }), whole({ up_bps: 4 * MBPS })];
  const both = { ...cap, blocked: true };
  const after = (from: WholeLimit, to: WholeLimit) => told("Chrome", from, to, "bits");
  assert.equal(after(none, blocked), "Chrome is blocked.");
  assert.equal(after(none, { ...blocked, schedule: NIGHT }), "Chrome is blocked from 22:00 to 06:00, every day.");
  assert.equal(after(blocked, { ...blocked, quota: FIVE_GB }), "Chrome is blocked after 5 GB a day.");
  assert.equal(after(blocked, none), "Chrome is unblocked.");
  assert.equal(after(both, cap), "Chrome is unblocked. Its uploads stay capped at 4 Mbps.");
  assert.equal(after(both, { ...cap, up_bps: MBPS }), "Chrome uploads at 1 Mbps at most.");
  assert.equal(after(none, cap), "Chrome uploads at 4 Mbps at most.");
  assert.equal(
    after(none, { ...cap, schedule: NIGHT, quota: FIVE_GB }),
    "Chrome uploads at 4 Mbps at most after 5 GB a day, from 22:00 to 06:00, every day.",
  );
  assert.equal(after(cap, none), "The cap on Chrome is removed.");
  assert.equal(after(both, none), "The limits on Chrome are removed.");
});
