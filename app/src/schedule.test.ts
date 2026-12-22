import assert from "node:assert/strict";
import { test } from "node:test";
import { formatQuota, fromClock, quotaFromField, scheduleError, scheduleText, toClock, waitingText } from "./schedule.ts";

test("times convert both ways", () => {
  assert.equal(toClock(0), "00:00");
  assert.equal(toClock(1325), "22:05");
  assert.equal(fromClock("22:05"), 1325);
  assert.equal(fromClock(""), null);
  assert.equal(fromClock("24:00"), null);
});

test("a schedule reads as a sentence", () => {
  const at = (days: number) => scheduleText({ from: 1320, to: 360, days });
  assert.equal(at(127), "22:00 to 06:00, every day");
  assert.equal(at(0b0011111), "22:00 to 06:00, Monday to Friday");
  assert.equal(at(0b1100000), "22:00 to 06:00, weekends");
  assert.equal(at(0b0000101), "22:00 to 06:00, Mon, Wed");
  const schedule = { from: 540, to: 1020, days: 127 };
  assert.equal(waitingText({ schedule }), "Off now. On from 09:00 to 17:00, every day.");
  const quota = { bytes: 5e9, period: "day" as const };
  assert.equal(waitingText({ quota, used: 1.2e9 }), "Off now. On after 5.0 GB today (3.8 GB to go).");
  assert.equal(waitingText({ quota, used: 5e9 }), "Off now.");
  // A quota already used up leaves only the hours to wait for.
  assert.equal(waitingText({ schedule, quota, used: 6e9 }), "Off now. On from 09:00 to 17:00, every day.");
});

test("a schedule that cannot be saved says why", () => {
  assert.equal(scheduleError(60, 120, 1), null);
  assert.equal(scheduleError(null, 120, 1), "Enter both times.");
  assert.equal(scheduleError(60, 60, 1), "The two times are the same.");
  assert.equal(scheduleError(60, 120, 0), "Choose at least one day.");
});

test("a quota is typed in GB", () => {
  assert.equal(quotaFromField(" 2.5 "), 2.5e9);
  assert.equal(quotaFromField("0.001"), 1e6);
  for (const bad of ["", "0", "2,5", "-1", "x", "2000000"]) assert.equal(quotaFromField(bad), null, bad);
  assert.equal(formatQuota(2.5e9), "2.5");
});
