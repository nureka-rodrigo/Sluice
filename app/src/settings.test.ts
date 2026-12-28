import assert from "node:assert/strict";
import { test } from "node:test";
import {
  actionLabel,
  clearsResult,
  elevatedAction,
  resultText,
  RETENTION_TEXT,
  serviceCard,
  startupNote,
  TRAY_HELPER,
  uninstallText,
  type ServiceAction,
} from "./settings.ts";
import { LINUX } from "./platform.ts";
import type { Elevated, ServiceState } from "./types";

test("a missing service offers only Set up", () => {
  assert.deepEqual(serviceCard("not_installed"), { label: "Not installed", actions: ["setup"] });
});

test("a stopped service offers Start, Repair and Uninstall", () => {
  assert.deepEqual(serviceCard("stopped"), { label: "Stopped", actions: ["start", "repair", "uninstall"] });
});

test("a running service offers Stop, Repair and Uninstall", () => {
  assert.deepEqual(serviceCard("running"), { label: "Running", actions: ["stop", "repair", "uninstall"] });
});

test("a service on its way up or down offers nothing, so no stale button can be pressed", () => {
  assert.deepEqual(serviceCard("starting"), { label: "Starting", actions: [] });
  assert.deepEqual(serviceCard("stopping"), { label: "Stopping", actions: [] });
});

test("an unreadable state offers nothing", () => {
  assert.deepEqual(serviceCard("unknown"), { label: "Unknown", actions: [] });
  assert.deepEqual(serviceCard(null), { label: "Unknown", actions: [] });
});

test("repair runs setup", () => {
  assert.equal(elevatedAction("repair", false), "setup");
  assert.equal(elevatedAction("setup", false), "setup");
});

test("uninstall keeps the history unless the box is ticked", () => {
  assert.equal(elevatedAction("uninstall", false), "uninstall");
  assert.equal(elevatedAction("uninstall", true), "uninstall_purge");
});

test("the delete-history box changes nothing for the other actions", () => {
  for (const a of ["setup", "start", "stop", "repair"] as const) {
    assert.equal(elevatedAction(a, true), elevatedAction(a, false), a);
  }
  assert.equal(elevatedAction("start", true), "start");
  assert.equal(elevatedAction("stop", true), "stop");
});

test("buttons are named for what they do", () => {
  assert.deepEqual(
    (["setup", "start", "stop", "repair", "uninstall"] as const).map(actionLabel),
    ["Set up", "Start", "Stop", "Repair", "Uninstall"],
  );
});

test("a finished run says nothing, a cancelled one says so", () => {
  assert.equal(resultText("stop", { result: "done" }), null);
  assert.equal(resultText("stop", { result: "cancelled" }), "Stop was cancelled.");
  assert.equal(resultText("repair", { result: "cancelled" }), "Repair was cancelled.");
  assert.equal(resultText("setup", { result: "cancelled" }), "Set up was cancelled.");
});

test("a failed run shows the code and the command to try, repair using setup", () => {
  const failed: Elevated = { result: "failed", code: 5 };
  assert.equal(resultText("stop", failed), "Stop failed (code 5). Run sluiced stop from an administrator terminal to see why.");
  assert.equal(resultText("repair", failed), "Repair failed (code 5). Run sluiced setup from an administrator terminal to see why.");
  assert.equal(resultText("uninstall", failed), "Uninstall failed (code 5). Run sluiced uninstall from an administrator terminal to see why.");
});

test("a missing sluiced.exe is said plainly for every action", () => {
  for (const a of ["setup", "start", "stop", "repair", "uninstall"] as const) {
    assert.equal(resultText(a, { result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.", a);
  }
});

test("where a package brings the service, the app only starts and stops it", () => {
  assert.deepEqual(serviceCard("running", LINUX), { label: "Running", actions: ["stop"] });
  assert.deepEqual(serviceCard("stopped", LINUX), { label: "Stopped", actions: ["start"] });
  assert.deepEqual(serviceCard("not_installed", LINUX), { label: "Not installed", actions: [] });
  assert.equal(resultText("stop", { result: "failed", code: 1 }, LINUX), "Stop failed (code 1). Run sudo sluiced stop in a terminal to see why.");
});

test("the pinned texts", () => {
  assert.equal(RETENTION_TEXT, "Sluice keeps the last day by the minute, the last 31 days by the hour and the last 2 years by the day.");
  assert.equal(startupNote(true), "Sluice starts next to the clock, with no window.");
  assert.equal(startupNote(false), "The window opens when you sign in.");
  assert.equal(TRAY_HELPER, "Sluice stays next to the clock when you close the window. Turn this off and closing quits.");
});

test("no Settings text contains a semicolon", () => {
  const states: (ServiceState | null)[] = ["not_installed", "stopped", "starting", "running", "stopping", "unknown", null];
  const actions: ServiceAction[] = ["setup", "start", "stop", "repair", "uninstall"];
  const results: Elevated[] = [{ result: "done" }, { result: "cancelled" }, { result: "failed", code: 1223 }, { result: "no_daemon_exe" }];
  const texts = [RETENTION_TEXT, startupNote(true), startupNote(false), TRAY_HELPER];
  for (const s of states) texts.push(serviceCard(s).label);
  for (const a of actions) {
    texts.push(actionLabel(a));
    for (const r of results) texts.push(resultText(a, r) ?? "");
  }
  for (const t of texts) assert.ok(!t.includes(";"), t);
});

test("a result stays while its own run settles, even if the run changed the state", () => {
  // Repair stopped the service then failed, or a purge removed it then failed.
  assert.equal(clearsResult(true, "running", "stopped"), false);
  assert.equal(clearsResult(true, "stopped", "not_installed"), false);
});

test("after the run settles, a later change of state clears the result and no change keeps it", () => {
  assert.equal(clearsResult(false, "stopped", "running"), true);
  assert.equal(clearsResult(false, null, "stopped"), true);
  assert.equal(clearsResult(false, "not_installed", "not_installed"), false);
});

test("uninstalling says what happens to blocks only when there are some", () => {
  assert.equal(uninstallText(false), "Nothing is measured until you set it up again.");
  assert.equal(uninstallText(true), "Nothing is measured until you set it up again, and all your limits are lifted.");
});
