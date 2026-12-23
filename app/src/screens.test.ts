import assert from "node:assert/strict";
import { test } from "node:test";
import { hasSigns, SCREENS } from "./screens.ts";

test("every screen has a bank that folds to icons, but the names of hosts and types have none", () => {
  for (const { screen } of SCREENS) assert.ok(hasSigns(screen, "apps"), screen);
  assert.ok(!hasSigns("history", "hosts"));
  assert.ok(!hasSigns("history", "types"));
  // What History lists says nothing about the other screens.
  assert.ok(hasSigns("log", "hosts"));
});
