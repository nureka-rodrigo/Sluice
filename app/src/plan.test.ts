import assert from "node:assert/strict";
import { test } from "node:test";
import { allowanceText, parseAllowance, planNote, planOutlook } from "./plan.ts";
import type { PlanStatus } from "./types";

const at = (month: number, day: number) => new Date(2026, month - 1, day, 12).getTime() / 1000;
const status = (part: Partial<PlanStatus>): PlanStatus => ({
  up: 2e9,
  down: 10e9,
  allowance: 100e9,
  start: at(12, 5),
  end: at(12, 31),
  runs_out: null,
  ...part,
});

test("an allowance is typed in GB", () => {
  assert.equal(parseAllowance(" 100 "), 100e9);
  assert.equal(parseAllowance("0.5"), 5e8);
  for (const bad of ["", " ", "abc", "1,5", "0", "0.01", "-3", "2000000", "Infinity"]) {
    assert.equal(parseAllowance(bad), null, bad);
  }
  assert.equal(allowanceText(100e9), "100");
  assert.equal(allowanceText(1.5e9), "1.5");
});

test("the month card says what was counted and since when", () => {
  assert.equal(planNote(status({})), "↓ 10.0 GB · ↑ 2.0 GB · since Dec 5");
});

test("the outlook says how much is used and when it runs out", () => {
  assert.equal(planOutlook(status({})), "12% of your 100 GB internet plan.");
  assert.equal(
    planOutlook(status({ runs_out: at(12, 20) })),
    "12% of your 100 GB internet plan. At this rate it runs out on Dec 20.",
  );
  assert.equal(planOutlook(status({ down: 99e9, runs_out: at(12, 20) })), "Your 100 GB internet plan is used up.");
  // 99.9% is not yet all of it.
  assert.equal(planOutlook(status({ up: 0, down: 99.9e9 })), "99% of your 100 GB internet plan.");
});
