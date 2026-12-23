import { test } from "node:test";
import assert from "node:assert/strict";
import { edgeText, historyTitle, mostlyText, periodText, wholeText } from "./historyWords.ts";

const at = (day: number, hour = 0, minute = 0) => new Date(2026, 11, day, hour, minute).getTime() / 1000;
const NOW = new Date(2026, 11, 18, 15, 42);
const app = (name: string, bytes: number, id = `c:\\${name}.exe`) => ({ app: id, name, up: 0, down: bytes });

test("the time on show, in words", () => {
  assert.equal(periodText("5m", null, false, NOW), "in the last 5 minutes");
  assert.equal(periodText("1h", null, false, NOW), "in the last hour");
  assert.equal(periodText("24h", null, false, NOW), "in the last 24 hours");
  assert.equal(periodText("7d", null, false, NOW), "in the last 7 days");
  assert.equal(periodText("30d", null, true, NOW), "in the last 30 days");
  assert.equal(periodText("1y", null, true, NOW), "in the last year");
});

test("a part of it, by the clock", () => {
  assert.equal(periodText("1h", { from: at(18, 11, 20), to: at(18, 11, 23) }, false, NOW), "between 11:20 and 11:23");
  assert.equal(periodText("1h", { from: at(18, 15, 20), to: null }, false, NOW), "since 15:20");
  assert.equal(periodText("24h", { from: at(17, 21), to: at(17, 22) }, false, NOW), "yesterday, 21:00 to 22:00");
  assert.equal(periodText("7d", { from: at(15, 21), to: at(15, 22) }, false, NOW), "on Dec 15, 21:00 to 22:00");
  assert.equal(periodText("7d", { from: at(15, 21), to: at(16, 3) }, false, NOW), "from Dec 15, 21:00 to Dec 16, 03:00");
  assert.equal(periodText("7d", { from: at(15, 21), to: null }, false, NOW), "since Dec 15, 21:00");
  // Up to midnight is still that day.
  assert.equal(periodText("24h", { from: at(17, 21), to: at(18) }, false, NOW), "yesterday, 21:00 to 00:00");
  assert.equal(periodText("24h", { from: at(18), to: null }, false, NOW), "today");
});

test("a part of it, by the day", () => {
  assert.equal(periodText("30d", { from: at(14), to: at(15) }, true, NOW), "on Dec 14");
  assert.equal(periodText("30d", { from: at(17), to: at(18) }, true, NOW), "yesterday");
  assert.equal(periodText("30d", { from: at(18), to: null }, true, NOW), "today");
  assert.equal(periodText("30d", { from: at(3), to: at(15) }, true, NOW), "from Dec 3 to Dec 14");
  assert.equal(periodText("30d", { from: at(3), to: null }, true, NOW), "since Dec 3");
});

test("the title says how much, when, and what it mostly was", () => {
  const when = "in the last hour";
  assert.equal(historyTitle(1e9, when), "1.0 GB in the last hour");
  assert.equal(historyTitle(0, when), "No traffic in the last hour");
  assert.equal(mostlyText([app("Chrome", 9e8), app("Teams", 1e8)]), "Mostly Chrome");
  assert.equal(mostlyText([app("Chrome", 5e8), app("Teams", 5e8)]), "");
  assert.equal(mostlyText([app("Chrome", 5e8)]), "All of it Chrome");
  assert.equal(mostlyText([app("Other", 9e8, ""), app("Teams", 1e8)]), "");
  assert.equal(mostlyText([app("Service Host", 9e8, "c:\\windows\\system32\\svchost.exe"), app("Teams", 1e8)]), "Mostly Windows services");
  assert.equal(mostlyText([]), "");
  assert.equal(mostlyText([app("Chrome", 0)]), "");
});

test("the way back from a part names what it goes back to", () => {
  assert.equal(wholeText("1h"), "Show the whole hour");
  assert.equal(wholeText("7d"), "Show all 7 days");
  assert.equal(wholeText("1y"), "Show the whole year");
});

test("an end of a part, for whoever moves it", () => {
  assert.equal(edgeText(at(18, 11, 20), "from", false, NOW), "11:20");
  assert.equal(edgeText(at(17, 21), "to", false, NOW), "Dec 17, 21:00");
  assert.equal(edgeText(at(14), "from", true, NOW), "Dec 14");
  // The last day is the one before the midnight it ends at.
  assert.equal(edgeText(at(15), "to", true, NOW), "Dec 14");
});
