import assert from "node:assert/strict";
import { test } from "node:test";
import { hasSigns, saysCutOff, SCREENS } from "./screens.ts";

test("every screen has a bank that folds to icons, but the names of hosts and types have none", () => {
  for (const { screen } of SCREENS) assert.ok(hasSigns(screen, "apps"), screen);
  assert.ok(!hasSigns("history", "hosts"));
  assert.ok(!hasSigns("history", "types"));
  // What History lists says nothing about the other screens.
  assert.ok(hasSigns("log", "hosts"));
});

test("being cut off is said once on every screen", () => {
  // These two have it on their bank, with the way back.
  assert.deepEqual(SCREENS.filter((s) => !saysCutOff(s.screen)).map((s) => s.screen), ["now", "limits"]);
});
