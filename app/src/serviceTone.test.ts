import assert from "node:assert/strict";
import { test } from "node:test";
import { serviceTone } from "./serviceTone.ts";

test("the service chip's tone follows the state", () => {
  assert.equal(serviceTone("running"), "positive");
  assert.equal(serviceTone("stopped"), "warning");
  assert.equal(serviceTone("not_installed"), "warning");
  assert.equal(serviceTone("starting"), "progress");
  assert.equal(serviceTone("stopping"), "progress");
  assert.equal(serviceTone("unknown"), "neutral");
  assert.equal(serviceTone(null), "neutral");
});
