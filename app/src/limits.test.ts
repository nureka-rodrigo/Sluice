import assert from "node:assert/strict";
import { test } from "node:test";
import {
  BLOCK_HINT,
  blockDidNothing,
  blockedNote,
  changeFailed,
  limitable,
  limitOf,
  promptFailed,
  promptHelper,
  STOPPED_NOTE,
  withLimited,
} from "./limits.ts";
import type { AppStat, LimitsReply, LimitStatus } from "./types";

function rule(app: string, extra: Partial<LimitStatus> = {}): LimitStatus {
  return { app, name: "A", blocked: true, up_bps: null, active: true, ...extra };
}

function reply(...rules: LimitStatus[]): LimitsReply {
  return { rules, prompt: true, problem: null };
}

const steam: AppStat = {
  app: "c:\\steam.exe",
  name: "Steam",
  pids: [1],
  rate: { up_bps: 1, down_bps: 2 },
  total: { up: 3, down: 4 },
};

test("only an ordinary program path that is not on the never list is limitable", () => {
  for (const ok of ["c:\\games\\x.exe", "D:\\Program Files (x86)\\a-b\\c.d.exe"]) {
    assert.equal(limitable(ok), true, ok);
  }
  for (const bad of [
    "system",
    "unknown",
    "",
    "c:",
    "c:\\",
    "c:\\dir\\",
    "\\\\server\\share\\x.exe",
    "c:\\windows\\system32\\svchost.exe",
    "c:\\sluice\\SluiceD.exe",
    "c:\\a\\sluice-app.exe",
    "c:\\a\\sluice.exe",
    "c:\\a\\svchost.exe.",
    "c:\\a\\svchost.exe ",
    "c:\\a\\svchost.exe::$data",
    "c:\\a\\..\\b.exe",
    "c:\\a.exe\" prompt off \"",
    "c:\\a\r\n.exe",
    `c:\\${"a".repeat(1025)}.exe`,
  ]) {
    assert.equal(limitable(bad), false, JSON.stringify(bad));
  }
});

test("limited apps are listed even without traffic", () => {
  const idle = "c:\\idle.exe";
  const apps = [steam];
  const rows = withLimited(apps, reply(rule(steam.app), rule(idle, { name: "Idle" })));
  assert.deepEqual(rows, [
    steam,
    { app: idle, name: "Idle", pids: [], rate: { up_bps: 0, down_bps: 0 }, total: { up: 0, down: 0 } },
  ]);
  assert.equal(rows[0], steam);
  assert.equal(withLimited(apps, null), apps);
  assert.equal(withLimited(apps, reply()), apps);
});

test("the limit of one app", () => {
  const r = rule(steam.app);
  assert.equal(limitOf(reply(r), steam.app), r);
  assert.equal(limitOf(reply(r), "c:\\other.exe"), undefined);
  assert.equal(limitOf(null, steam.app), undefined);
});

test("the card counts blocks and never calls one that is off blocked", () => {
  assert.equal(blockedNote(null), null);
  assert.equal(blockedNote(reply()), null);
  assert.equal(blockedNote(reply(rule("a"), rule("b"))), "2 blocked");
  assert.equal(blockedNote(reply(rule("a", { active: false }))), "1 not in effect");
  assert.equal(blockedNote(reply(rule("a"), rule("b", { active: false }))), "1 blocked · 1 not in effect");
});

test("what a failed change says", () => {
  assert.equal(changeFailed("Steam", true, { result: "done" }), null);
  assert.equal(changeFailed("Steam", true, { result: "cancelled" }), "Block was cancelled.");
  assert.equal(changeFailed("Steam", false, { result: "cancelled" }), "Unblock was cancelled.");
  assert.equal(changeFailed("Steam", true, { result: "failed", code: 2 }), "Could not block Steam (code 2).");
  assert.equal(changeFailed("Steam", false, { result: "failed", code: 1 }), "Could not unblock Steam (code 1).");
  assert.equal(changeFailed("Steam", true, { result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.");

  assert.equal(promptFailed({ result: "done" }), null);
  assert.equal(promptFailed({ result: "cancelled" }), "The change was cancelled.");
  assert.equal(promptFailed({ result: "failed", code: 1 }), "Could not change the setting (code 1).");
  assert.equal(promptFailed({ result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.");
});

test("a block that did not take says why", () => {
  const app = "c:\\a.exe";
  assert.equal(blockDidNothing(reply(rule(app)), app), null);
  assert.equal(blockDidNothing(reply(rule(app, { active: false })), app), "Block is not in effect.");
  const off = { ...reply(rule(app, { active: false })), problem: "Windows Firewall is off, so blocks do not work." };
  assert.equal(blockDidNothing(off, app), off.problem);
  // The service stopped answering: nothing is known.
  assert.equal(blockDidNothing(null, app), null);
});

test("the fixed texts", () => {
  assert.equal(BLOCK_HINT, "Cuts this program off. Windows still does name lookups and background downloads for it.");
  assert.equal(STOPPED_NOTE, "Blocked apps stay blocked while the service is stopped.");
  assert.equal(promptHelper(true), "Windows asks before any block is added or removed.");
  assert.equal(promptHelper(false), "Any program you run can block or unblock apps.");
  for (const text of [BLOCK_HINT, STOPPED_NOTE, promptHelper(true), promptHelper(false)]) {
    assert.ok(!text.includes(";"), text);
  }
});
