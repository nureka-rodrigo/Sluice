import assert from "node:assert/strict";
import { test } from "node:test";
import { alertText, alertTitle, alertWhen, keepRows, mutedName } from "./alerts.ts";
import type { Alert } from "./types";

const alert = (kind: Alert["kind"]): Alert => ({ id: 1, at: 0, kind, app: "c:\\a\\sync.exe", name: "Sync", bytes: 250e6 });

test("an alert says what happened", () => {
  assert.equal(alertTitle(alert("new_app")), "New app online");
  assert.equal(alertText(alert("new_app")), "Sync used the internet for the first time.");
  assert.equal(alertTitle(alert("unusual_upload")), "Unusual upload");
  assert.equal(alertText(alert("unusual_upload")), "Sync uploaded 250 MB in 10 minutes.");
});

test("a time today has no date", () => {
  const now = new Date(2026, 11, 22, 18, 0);
  const at = (d: number, h: number, m: number) => new Date(2026, 11, d, h, m).getTime() / 1000;
  assert.equal(alertWhen(at(22, 9, 5), now), "09:05");
  assert.equal(alertWhen(at(21, 23, 59), now), "Dec 21, 23:59");
});

test("rows already shown keep their object", () => {
  const old = [{ ...alert("new_app"), id: 2 }, alert("new_app")];
  const read = () => old.map((a) => ({ ...a }));
  assert.equal(keepRows(old, read()), old);
  const more = keepRows(old, [{ ...alert("new_app"), id: 3 }, ...read()]);
  assert.equal(more.length, 3);
  assert.equal(more[1], old[0]);
  // The count started over and the number names another alert.
  const other = { ...alert("new_app"), app: "c:\\b.exe" };
  assert.notEqual(keepRows([alert("new_app")], [other])[0].app, alert("new_app").app);
});

test("a silenced program is named by its file", () => {
  assert.equal(mutedName("c:\\u\\app-*\\sync.exe"), "sync.exe");
  assert.equal(mutedName("system"), "system");
});

test("a program blocked for being new says so", () => {
  const alert = { id: 1, at: 0, kind: "new_app", app: "a", name: "A", bytes: 0 } as const;
  assert.equal(alertText(alert, true), "A was new, so Sluice blocked it.");
  assert.equal(alertText(alert), "A used the internet for the first time.");
});

test("a changed network setting is told by its value or a count", () => {
  const alert = { id: 1, at: 0, kind: "hosts_changed", app: "", name: "1.2.3.4 bank.example", bytes: 0 } as const;
  assert.equal(alertTitle(alert), "Hosts file changed");
  assert.equal(alertText(alert), "A line was added to the hosts file: 1.2.3.4 bank.example.");
  assert.equal(alertText({ ...alert, name: "", bytes: 40 }), "40 lines were added to the hosts file.");
  assert.equal(alertText({ ...alert, name: "" }), "The hosts file changed.");
  assert.equal(
    alertText({ ...alert, kind: "proxy_changed", name: "" }),
    "A user's proxy settings changed. Check them in Windows Settings.",
  );
});

test("a new device, and many at once", () => {
  const a = { id: 1, at: 0, kind: "new_device" as const, app: "", name: "a4:83:e7:00:00:01 at 192.168.1.9", bytes: 0, program: "" };
  assert.equal(alertTitle(a), "New device on your network");
  assert.equal(alertText(a), "Sluice has not seen this device here before: a4:83:e7:00:00:01 at 192.168.1.9.");
  assert.equal(alertText({ ...a, name: "", bytes: 6 }), "6 devices not seen here before.");
});
