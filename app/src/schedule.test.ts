import assert from "node:assert/strict";
import { test } from "node:test";
import { fromClock, scheduleError, scheduleText, toClock, waitingText } from "./schedule.ts";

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
  assert.equal(waitingText({ from: 540, to: 1020, days: 127 }), "Off now. On from 09:00 to 17:00, every day.");
});

test("a schedule that cannot be saved says why", () => {
  assert.equal(scheduleError(60, 120, 1), null);
  assert.equal(scheduleError(null, 120, 1), "Enter both times.");
  assert.equal(scheduleError(60, 60, 1), "The two times are the same.");
  assert.equal(scheduleError(60, 120, 0), "Choose at least one day.");
});
