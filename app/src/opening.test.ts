import { test } from "node:test";
import assert from "node:assert/strict";
import { depthOf, SHUT } from "./gateRules.ts";
import { MIN_CAP, SLIDER_CAP } from "./limits.ts";
import { depthAt, placeOf, UPLOADS } from "./opening.ts";

test("every cap is in the water of the uploads, and only a block goes through the downloads", () => {
  assert.equal(placeOf(0), 0);
  assert.ok(placeOf(depthOf(SLIDER_CAP)) > 0);
  assert.ok(Math.abs(placeOf(depthOf(MIN_CAP)) - UPLOADS) < 1e-9);
  assert.equal(placeOf(SHUT), 1);
});

test("a place in the opening and a depth are two names for one thing", () => {
  let last = -1;
  for (let depth = 0; depth <= 1.0001; depth += 0.05) {
    const place = placeOf(depth);
    assert.ok(place > last);
    last = place;
    assert.ok(Math.abs(depthAt(place) - depth) < 1e-9, `${depth}`);
  }
  assert.equal(depthAt(-0.4), 0, "above the opening is all the way up");
  assert.equal(depthAt(1.7), SHUT);
});
