import { test } from "node:test";
import assert from "node:assert/strict";
import { amountText, hoursToday, holdsText, limitsTitle, minuteOf, notLimited, stateText } from "./limitRows.ts";
import type { LimitStatus, Schedule } from "./types";

const EVERY = 0b1111111;
const on = (...days: number[]) => days.reduce((bits, d) => bits | (1 << d), 0);
const hours = (from: number, to: number, days = EVERY): Schedule => ({ from: from * 60, to: to * 60, days });
/** 23 December 2026 is a Wednesday. */
const at = (hour: number, minute = 0, day = 23) => new Date(2026, 11, day, hour, minute);
const rule = (more: Partial<LimitStatus> = {}): LimitStatus => ({
  app: "c:\\apps\\a.exe",
  name: "a",
  blocked: true,
  up_bps: null,
  active: true,
  cap_active: false,
  ...more,
});
const cap = { blocked: false, active: false, up_bps: 500_000, cap_active: true };

test("minutes are counted from midnight here", () => {
  assert.equal(minuteOf(at(0)), 0);
  assert.equal(minuteOf(at(13, 45)), 825);
});

test("a limit without hours holds all day", () => {
  assert.deepEqual(hoursToday(null, at(9)), [{ from: 0, to: 1440 }]);
});

test("hours count on the days they start on", () => {
  assert.deepEqual(hoursToday(hours(8, 17), at(9)), [{ from: 480, to: 1020 }]);
  assert.deepEqual(hoursToday(hours(8, 17, on(2)), at(9)), [{ from: 480, to: 1020 }], "Wednesday");
  assert.deepEqual(hoursToday(hours(8, 17, on(0, 1, 3)), at(9)), []);
  assert.deepEqual(hoursToday(hours(8, 17, on(6)), at(9, 0, 27)), [{ from: 480, to: 1020 }], "Sunday is the last");
});

test("hours over midnight end on the next day", () => {
  assert.deepEqual(hoursToday(hours(22, 6), at(9)), [{ from: 0, to: 360 }, { from: 1320, to: 1440 }]);
  assert.deepEqual(hoursToday(hours(22, 6, on(1)), at(9)), [{ from: 0, to: 360 }], "what began on Tuesday");
  assert.deepEqual(hoursToday(hours(22, 6, on(2)), at(9)), [{ from: 1320, to: 1440 }], "what begins today");
  assert.deepEqual(hoursToday(hours(22, 6, on(6)), at(9, 0, 28)), [{ from: 0, to: 360 }], "from Sunday to Monday");
  assert.deepEqual(hoursToday(hours(17, 0), at(9)), [{ from: 1020, to: 1440 }], "nothing is left for the next day");
});

test("what a limit does, and when", () => {
  assert.equal(holdsText(rule(), "bits"), "Blocked");
  assert.equal(holdsText(rule({ schedule: hours(17, 0) }), "bits"), "Blocked from 17:00 to 00:00, every day");
  assert.equal(holdsText(rule({ for_new: true }), "bits"), "Blocked for being new");
  assert.equal(holdsText(rule(cap), "bits"), "Uploads capped at 4 Mbps");
  assert.equal(holdsText(rule(cap), "bytes"), "Uploads capped at 500 KB/s");
  assert.equal(holdsText(rule({ ...cap, quota: { bytes: 20e9, period: "month" } }), "bits"), "Uploads capped at 4 Mbps after 20 GB a month");
  // Both are kept. The block is the one that counts.
  assert.equal(holdsText(rule({ up_bps: 500_000, cap_active: true }), "bits"), "Blocked");
});

test("a limit in effect says how long it holds", () => {
  const says = (more: Partial<LimitStatus>, now: Date) => stateText(rule(more), null, now);
  assert.equal(says({}, at(9)), "On all the time");
  assert.equal(says(cap, at(9)), "On all the time");
  assert.equal(says({ schedule: hours(8, 17) }, at(9)), "On until 17:00");
  assert.equal(says({ schedule: hours(17, 0) }, at(20)), "On until midnight");
  assert.equal(says({ schedule: hours(22, 6) }, at(23)), "On until 06:00 tomorrow");
  assert.equal(says({ schedule: hours(22, 6) }, at(3)), "On until 06:00");
});

test("an amount that is used up holds to the end of its day or month", () => {
  const says = (more: Partial<LimitStatus>, now: Date) => stateText(rule(more), null, now);
  const day = { quota: { bytes: 5e9, period: "day" as const }, used: 6e9 };
  const month = { quota: { bytes: 5e9, period: "month" as const }, used: 6e9 };
  assert.equal(says(day, at(9)), "On until midnight");
  assert.equal(says(month, at(9)), "On until the end of the month");
  // Whichever is over first.
  assert.equal(says({ ...month, schedule: hours(8, 17) }, at(9)), "On until 17:00");
  assert.equal(says({ ...day, schedule: hours(22, 6) }, at(23)), "On until midnight");
  assert.equal(says({ ...month, schedule: hours(22, 6) }, at(23, 0, 31)), "On until midnight", "on the last day");
});

test("a limit that waits says for what", () => {
  const waits = { active: false, waiting: true };
  const says = (more: Partial<LimitStatus>, now: Date) => stateText(rule({ ...waits, ...more }), null, now);
  assert.equal(says({ schedule: hours(17, 0) }, at(9)), "Off until 17:00");
  assert.equal(says({ schedule: hours(8, 17) }, at(20)), "Off until 08:00 tomorrow");
  assert.equal(says({ schedule: hours(8, 17, on(5, 6)) }, at(9)), "Off until Saturday, 08:00");
  assert.equal(says({ schedule: hours(8, 9, on(2)) }, at(9)), "Off until next Wednesday, 08:00");
  assert.equal(says({ schedule: hours(8, 9, on(2)) }, at(7)), "Off until 08:00");
  const month = { quota: { bytes: 20e9, period: "month" as const }, used: 4.7e9 };
  assert.equal(says(month, at(9)), "Off for another 15.3 GB");
  assert.equal(says({ ...month, schedule: hours(17, 0) }, at(9)), "Off until 17:00 at the earliest");
  assert.equal(says({ ...month, schedule: hours(8, 17) }, at(9)), "Off for another 15.3 GB", "its hours are here");
});

test("a limit that has no effect says so, with the reason where it is known", () => {
  assert.equal(stateText(rule({ active: false }), "Windows Firewall is off.", at(9)), "Not in effect. Windows Firewall is off.");
  assert.equal(stateText(rule({ active: false }), null, at(9)), "Not in effect");
  assert.equal(stateText(rule({ ...cap, cap_active: false }), null, at(9)), "Not in effect");
  assert.equal(stateText(rule({ waiting: true, schedule: hours(17, 0) }), null, at(9)), "Should be off now, but is still in force.");
});

test("an amount shows how much of it is gone", () => {
  assert.equal(amountText(rule()), null);
  const quota = { bytes: 20e9, period: "month" as const };
  assert.deepEqual(amountText(rule({ quota, used: 5e9 })), { share: 0.25, text: "5.0 GB of 20.0 GB used this month" });
  assert.deepEqual(amountText(rule({ quota: { ...quota, period: "day" } })), { share: 0, text: "0 B of 20.0 GB used today" });
  assert.equal(amountText(rule({ quota, used: 50e9 }))?.share, 1);
});

test("the title counts the limits and those in effect", () => {
  const off = rule({ active: false, waiting: true });
  assert.equal(limitsTitle([]), "No limits");
  assert.equal(limitsTitle([rule()]), "1 limit, in effect now");
  assert.equal(limitsTitle([off]), "1 limit, not in effect now");
  assert.equal(limitsTitle([rule(), rule(cap), off]), "3 limits, 2 in effect now");
  assert.equal(limitsTitle([rule(), rule(cap)]), "2 limits, both in effect now");
  assert.equal(limitsTitle([rule(), rule(cap), rule()]), "3 limits, all in effect now");
  assert.equal(limitsTitle([off, off]), "2 limits, none in effect now");
});

test("the apps without a limit are those that can have one, the busiest first", () => {
  const past = (app: string, bytes: number) => ({ app, name: app.split("\\").pop()!, up: bytes / 2, down: bytes / 2 });
  const live = (app: string) => ({ app, name: "live", pids: [1], rate: { up_bps: 0, down_bps: 0 }, total: { up: 1, down: 2 } });
  const list = notLimited(
    [live("c:\\apps\\new.exe"), live("c:\\apps\\b.exe"), live("system")],
    [past("c:\\apps\\a.exe", 10), past("c:\\apps\\b.exe", 40), past("c:\\apps\\held-1.3\\h.exe", 90), past("c:\\apps\\held-1.2\\h.exe", 80), past("unknown", 99)],
    ["c:\\apps\\held-1.3\\h.exe"],
  );
  assert.deepEqual(list.map((a) => [a.app, a.bytes]), [["c:\\apps\\b.exe", 40], ["c:\\apps\\a.exe", 10], ["c:\\apps\\new.exe", 0]]);
  assert.equal(list[0].name, "b.exe", "the name it had in the past, as the past knows more of them");
});
