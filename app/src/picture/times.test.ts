import { test } from "node:test";
import assert from "node:assert/strict";
import { eachText, stepText, timeMarks } from "./times.ts";

// Local-time dates, so the tests hold in any time zone.
const at = (day: number, hour = 0, minute = 0, month = 11, year = 2026) => new Date(year, month, day, hour, minute).getTime() / 1000;
const NOW = new Date(2026, 11, 18, 15, 42);
const texts = (from: number, to: number) => timeMarks(from, to).map((m) => m.text);

test("the time under a picture is told at round times, the newest first", () => {
  assert.deepEqual(texts(at(18, 10, 42), at(18, 11, 42)), ["11:40", "11:30", "11:20", "11:10", "11:00", "10:50"]);
  assert.deepEqual(texts(at(17, 15, 40), at(18, 15, 40)), ["15:00", "12:00", "09:00", "06:00", "03:00", "00:00", "21:00", "18:00"]);
  assert.deepEqual(texts(at(18, 11, 19), at(18, 11, 22)), ["11:22", "11:21", "11:20", "11:19"]);
});

test("a day has its name under its middle", () => {
  const week = timeMarks(at(11, 15), at(18, 15));
  assert.deepEqual(week.map((m) => m.text), ["Fri", "Thu", "Wed", "Tue", "Mon", "Sun", "Sat"]);
  assert.equal(week[0].t, at(18, 12));
  // The date where the days of the week would come round again.
  assert.deepEqual(texts(at(19, 0, 0, 10), at(19)), ["Dec 14", "Dec 7", "Nov 30", "Nov 23"]);
});

test("a year has its months", () => {
  const months = timeMarks(at(19, 0, 0, 11, 2025), at(19));
  assert.deepEqual(months.map((m) => m.text), ["Dec", "Nov", "Oct", "Sep", "Aug", "Jul", "Jun", "May", "Apr", "Mar", "Feb", "Jan"]);
  assert.equal(new Date(months[1].t * 1000).getDate(), 15);
});

test("a step is told as people would say it", () => {
  assert.equal(stepText(at(18, 11, 20), at(18, 11, 21), NOW), "11:20");
  assert.equal(stepText(at(18, 11, 15), at(18, 11, 30), NOW), "11:15 to 11:30");
  assert.equal(stepText(at(17, 23), at(18), NOW), "Yesterday, 23:00 to 00:00");
  assert.equal(stepText(at(15, 14), at(15, 16), NOW), "Tue, Dec 15, 14:00 to 16:00");
  assert.equal(stepText(at(18), at(19), NOW), "Today");
  assert.equal(stepText(at(17), at(18), NOW), "Yesterday");
  assert.equal(stepText(at(15), at(16), NOW), "Tue, Dec 15");
  assert.equal(stepText(at(30, 0, 0, 11, 2025), at(31, 0, 0, 11, 2025), NOW), "Tue, Dec 30, 2025");
  assert.equal(stepText(at(7), at(14), NOW), "Dec 7 to Dec 13");
  assert.equal(stepText(at(29, 0, 0, 11, 2025), at(5, 0, 0, 0), NOW), "Dec 29, 2025 to Jan 4");
});

test("what an amount is for", () => {
  assert.deepEqual([60, 300, 900, 3600, 7200, 86400, 604800].map(eachText), [
    "per minute",
    "per 5 minutes",
    "per 15 minutes",
    "per hour",
    "per 2 hours",
    "per day",
    "per week",
  ]);
});
