import assert from "node:assert/strict";
import { test } from "node:test";
import { bannerFor, type Action } from "./serviceBanner.ts";
import type { DaemonStatus, Elevated, ServiceState } from "./types";

const NOT_RUNNING: DaemonStatus = { state: "not_running" };
const CONNECTED: DaemonStatus = { state: "connected" };
const MISMATCH: DaemonStatus = {
  state: "version_mismatch",
  daemon_version: "0.1.0",
  daemon_protocol: 4,
  client_version: "0.1.0",
  client_protocol: 7,
};

function banner(service: ServiceState | null, extra: { busy?: Action | null; last?: { action: Action; result: Elevated } | null } = {}) {
  return bannerFor({ status: NOT_RUNNING, service, busy: extra.busy ?? null, last: extra.last ?? null });
}

test("a connected daemon needs no banner", () => {
  assert.equal(bannerFor({ status: CONNECTED, service: "running", busy: null, last: null }), null);
});

test("a status that is not known yet shows no banner", () => {
  assert.equal(bannerFor({ status: null, service: null, busy: null, last: null }), null);
});

test("a version mismatch keeps its text and offers nothing", () => {
  const b = bannerFor({ status: MISMATCH, service: "running", busy: null, last: null });
  assert.equal(
    b?.text,
    "Sluice service 0.1.0 (protocol 4) does not match this app 0.1.0 (protocol 7). Run the same build of both.",
  );
  assert.equal(b?.action, null);
});

test("a missing service offers Set up and says why it asks for administrator rights", () => {
  const b = banner("not_installed");
  assert.equal(
    b?.text,
    "Sluice needs its background service to see per-app traffic. Windows will ask for administrator rights once to install it.",
  );
  assert.deepEqual(b?.action, { kind: "setup", label: "Set up", busy: false });
});

test("a stopped service offers Start", () => {
  const b = banner("stopped");
  assert.equal(b?.text, "The Sluice service is installed but stopped.");
  assert.deepEqual(b?.action, { kind: "start", label: "Start", busy: false });
});

test("a service on its way up or down offers nothing", () => {
  assert.deepEqual(banner("starting"), { text: "The Sluice service is starting.", action: null });
  assert.deepEqual(banner("stopping"), { text: "The Sluice service is stopping.", action: null });
});

test("a running service that is not connected yet says it is connecting", () => {
  assert.deepEqual(banner("running"), { text: "Connecting to the Sluice service.", action: null });
});

test("an unreadable service state keeps the generic text and offers nothing", () => {
  for (const service of ["unknown", null] as const) {
    assert.deepEqual(banner(service), {
      text: "Sluice service is not running (start sluiced as administrator)",
      action: null,
    });
  }
});

test("while an action runs its button is disabled, so a second click is not offered", () => {
  assert.deepEqual(banner("not_installed", { busy: "setup" })?.action, { kind: "setup", label: "Setting up", busy: true });
  assert.deepEqual(banner("stopped", { busy: "start" })?.action, { kind: "start", label: "Starting", busy: true });
  // Busy with the other action does not disable this one's button.
  assert.equal(banner("stopped", { busy: "setup" })?.action?.busy, false);
});

test("a cancelled setup says so and keeps the button", () => {
  const b = banner("not_installed", { last: { action: "setup", result: { result: "cancelled" } } });
  assert.equal(b?.text, "Setup was cancelled. Sluice cannot show live traffic without it.");
  assert.equal(b?.action?.kind, "setup");
});

test("a cancelled start says so and keeps the button", () => {
  const b = banner("stopped", { last: { action: "start", result: { result: "cancelled" } } });
  assert.equal(b?.text, "Start was cancelled. Sluice cannot show live traffic without it.");
  assert.equal(b?.action?.kind, "start");
});

test("a failed setup shows the code and where to look", () => {
  const b = banner("not_installed", { last: { action: "setup", result: { result: "failed", code: 5 } } });
  assert.equal(b?.text, "Setup failed (code 5). Run sluiced setup from an administrator terminal to see why.");
  assert.equal(b?.action?.kind, "setup");
});

test("a failed start shows the code and where to look", () => {
  const b = banner("stopped", { last: { action: "start", result: { result: "failed", code: 1 } } });
  assert.equal(b?.text, "Start failed (code 1). Run sluiced start from an administrator terminal to see why.");
});

test("a missing sluiced.exe has no button to press", () => {
  const b = banner("not_installed", { last: { action: "setup", result: { result: "no_daemon_exe" } } });
  assert.deepEqual(b, { text: "Sluice cannot find sluiced.exe next to the app.", action: null });
});

test("a start whose installed exe is gone offers Set up, which puts it back", () => {
  const b = banner("stopped", { last: { action: "start", result: { result: "no_daemon_exe" } } });
  assert.equal(b?.text, "The installed copy of Sluice is missing. Set up will put it back.");
  assert.deepEqual(b?.action, { kind: "setup", label: "Set up", busy: false });
  assert.deepEqual(
    banner("stopped", { busy: "setup", last: { action: "start", result: { result: "no_daemon_exe" } } })?.action,
    { kind: "setup", label: "Setting up", busy: true },
  );
});

test("an old result is not shown once the service has moved on", () => {
  // Setup was cancelled earlier, but the service is now starting.
  const b = banner("starting", { last: { action: "setup", result: { result: "cancelled" } } });
  assert.equal(b?.text, "The Sluice service is starting.");
});

test("no banner text contains a semicolon", () => {
  const services: (ServiceState | null)[] = ["not_installed", "stopped", "starting", "running", "stopping", "unknown", null];
  const results: Elevated[] = [
    { result: "done" },
    { result: "cancelled" },
    { result: "failed", code: 1223 },
    { result: "no_daemon_exe" },
  ];
  const lasts = [null, ...(["setup", "start"] as const).flatMap((action) => results.map((result) => ({ action, result })))];
  for (const status of [NOT_RUNNING, MISMATCH]) {
    for (const service of services) {
      for (const last of lasts) {
        const text = bannerFor({ status, service, busy: null, last })?.text ?? "";
        assert.ok(!text.includes(";"), text);
      }
    }
  }
});
