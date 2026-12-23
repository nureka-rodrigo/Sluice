import { test } from "node:test";
import assert from "node:assert/strict";
import type { LimitChange, LimitsReply, LimitStatus, WholeLimit } from "./types";

/** What the app's Rust side answers in these tests. */
let list: () => Promise<LimitsReply>;
const asked: LimitChange[] = [];
const invoke = async (command: string, args: { change: LimitChange }) => {
  if (command === "limits_list") return list();
  if (command === "lockdown_state") return "off";
  if (command === "limits_change") {
    asked.push(args.change);
    return { result: "done" };
  }
  return null;
};
Object.assign(globalThis, {
  window: { __TAURI_INTERNALS__: { invoke }, localStorage: { getItem: () => null, setItem() {} }, addEventListener() {} },
  document: { activeElement: null, body: null, addEventListener() {}, querySelector: () => null },
});
const { limits, refreshLimits, setLimits } = await import("./limitsStore.ts");
const { gateFor, setLimit } = await import("./gateStore.ts");
const { movedTo, wholeOf } = await import("./gateRules.ts");

const rule = (app: string, extra: Partial<LimitStatus> = {}): LimitStatus => ({ app, name: "A", blocked: false, up_bps: 125_000, active: true, cap_active: true, ...extra });
const reply = (...rules: LimitStatus[]): LimitsReply => ({ rules, prompt: false, problem: null, cap_problem: null });
const later = <T>(value: T, ms: number) => new Promise<T>((done) => setTimeout(() => done(value), ms));

test("the gate of an older version shows the program's limit, and changing it keeps cap, times and amount", async () => {
  const [old, now] = ["c:\\p\\app-1.0.9\\a.exe", "c:\\p\\app-1.0.10\\a.exe"];
  const held = rule(now, { schedule: { from: 1320, to: 360, days: 127 }, quota: { bytes: 5e9, period: "day" } });
  list = async () => reply(held);
  setLimits(reply(held));
  assert.equal(gateFor(old, false).plate, gateFor(now, false).plate);
  assert.equal(gateFor(old, false).outline, gateFor(now, false).outline);

  asked.length = 0;
  await setLimit(old, "A", movedTo(wholeOf(held), { blocked: true, cap: held.up_bps }));
  const { app, limit } = asked[0] as { app: string; limit: WholeLimit };
  assert.equal(app, now, "the change goes to the path that has the limit");
  assert.deepEqual(limit, { blocked: true, up_bps: held.up_bps, schedule: held.schedule, quota: held.quota });
});

test("one read that fails does not open every gate, and a second one says that nothing is known", async () => {
  list = async () => reply(rule("c:\\a.exe"));
  await refreshLimits();
  list = () => Promise.reject("timed out");
  await refreshLimits();
  assert.equal(limits()?.rules.length, 1);
  await refreshLimits();
  assert.equal(limits(), null);
});

test("an answer that was asked for before a change does not undo it on the screen", async () => {
  list = () => later(reply(), 40);
  const slow = refreshLimits();
  list = async () => reply(rule("c:\\a.exe"));
  await refreshLimits();
  await slow;
  assert.equal(limits()?.rules.length, 1);
});
