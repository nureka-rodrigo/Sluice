import { test } from "node:test";
import assert from "node:assert/strict";
import { byDay, kindCounts, logTitle, pickAlerts, wordsOf } from "./logDays.ts";
import type { Alert } from "./types";

/** 23 December 2026 is a Wednesday. */
const now = new Date(2026, 11, 23, 14, 0);
let id = 100;
const alert = (kind: Alert["kind"], at: Date, more: Partial<Alert> = {}): Alert => ({
  id: id--,
  at: at.getTime() / 1000,
  kind,
  app: kind === "new_app" || kind === "unusual_upload" ? "c:\\apps\\drop.exe" : "",
  name: kind === "new_app" || kind === "unusual_upload" ? "Drop" : "",
  bytes: 0,
  ...more,
});
const at = (day: number, hour: number, month = 11) => new Date(2026, month, day, hour, 5);

test("alerts stand under the day they came on, the newest first", () => {
  const list = [
    alert("new_app", at(23, 9)),
    alert("dns_changed", at(23, 0)),
    alert("new_app", at(22, 23)),
    alert("new_device", at(21, 12)),
    alert("new_app", at(30, 12, 10)),
  ];
  const days = byDay(list, now);
  assert.deepEqual(days.map((d) => [d.title, d.alerts.length]), [
    ["Today", 2],
    ["Yesterday", 1],
    ["Monday, December 21", 1],
    ["Monday, November 30", 1],
  ]);
  assert.deepEqual(days[0].alerts, list.slice(0, 2), "the same objects, so that rows are kept");
  assert.equal(new Set(days.map((d) => d.key)).size, 4);
  assert.deepEqual(byDay([], now), []);
});

test("yesterday is a day of the calendar, also across a year", () => {
  const morning = new Date(2027, 0, 1, 0, 10);
  assert.deepEqual(byDay([alert("new_app", new Date(2026, 11, 31, 23, 50))], morning).map((d) => d.title), ["Yesterday"]);
});

test("the text begins with the name, which leads to the page of the app", () => {
  assert.deepEqual(wordsOf(alert("new_app", now), false), { name: "Drop", rest: " used the internet for the first time." });
  assert.deepEqual(wordsOf(alert("new_app", now), true), { name: "Drop", rest: " was new, so Sluice blocked it." });
  assert.deepEqual(wordsOf(alert("unusual_upload", now, { bytes: 420e6 }), false), { name: "Drop", rest: " uploaded 420 MB in 10 minutes." });
  assert.deepEqual(wordsOf(alert("new_app", now, { app: "system", name: "System" }), false).name, "Windows system");
  assert.deepEqual(wordsOf(alert("new_device", now, { name: "Tablet" }), false), { name: null, rest: "Sluice has not seen this device here before: Tablet." });
});

test("alerts are picked by kind and by what is typed", () => {
  const list = [
    alert("new_app", now),
    alert("unusual_upload", now, { name: "Cloud", app: "c:\\apps\\cloud.exe" }),
    alert("dns_changed", now, { name: "9.9.9.9" }),
    alert("proxy_changed", now),
    alert("hosts_changed", now),
    alert("new_device", now, { name: "Tablet" }),
  ];
  const kinds = (kind: Parameters<typeof pickAlerts>[1], query = "") => pickAlerts(list, kind, query).map((a) => a.kind);
  assert.deepEqual(kinds("all").length, 6);
  assert.deepEqual(kinds("apps"), ["new_app"]);
  assert.deepEqual(kinds("uploads"), ["unusual_upload"]);
  assert.deepEqual(kinds("network"), ["dns_changed", "proxy_changed", "hosts_changed"]);
  assert.deepEqual(kinds("devices"), ["new_device"]);
  assert.deepEqual(kinds("all", " TABLET "), ["new_device"]);
  assert.deepEqual(kinds("all", "9.9"), ["dns_changed"]);
  assert.deepEqual(kinds("all", "unusual"), ["unusual_upload"], "by its title");
  assert.deepEqual(kinds("all", "cloud.exe"), ["unusual_upload"], "by its file");
  assert.deepEqual(kinds("apps", "tablet"), []);
  assert.deepEqual(kindCounts(list, ""), { all: 6, apps: 1, uploads: 1, network: 3, devices: 1 });
  assert.deepEqual(kindCounts(list, "tablet"), { all: 1, apps: 0, uploads: 0, network: 0, devices: 1 });
});

test("the title counts the alerts and those that are new", () => {
  assert.equal(logTitle(0, 0), "No alerts");
  assert.equal(logTitle(1, 0), "1 alert");
  assert.equal(logTitle(1, 1), "1 new alert");
  assert.equal(logTitle(9, 0), "9 alerts");
  assert.equal(logTitle(9, 3), "9 alerts, 3 new");
  assert.equal(logTitle(4, 4), "4 new alerts");
});
