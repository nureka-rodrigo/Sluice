import { test } from "node:test";
import assert from "node:assert/strict";
import { layRows, MOST_LANES, rowMiddle } from "./rows.ts";

const roomy = (stage: number, scale = 1) => layRows(stage, scale, "roomy");

test("as many rows as fit, never more than eight, with room left for the line below them", () => {
  for (const stage of [180, 300, 420, 560, 700, 900, 1400]) {
    for (const spacing of ["roomy", "compact"] as const) {
      const r = layRows(stage, 1, spacing);
      assert.ok(r.room >= 1 && r.room <= MOST_LANES);
      assert.ok(r.first + r.room * r.height + r.below <= stage + 0.01, `${stage} ${spacing}`);
    }
  }
  assert.equal(roomy(1400).room, MOST_LANES);
  assert.ok(roomy(300).room < MOST_LANES);
});

test("rows are as tall as the window allows, up to a point", () => {
  assert.ok(roomy(700).height > roomy(560).height);
  assert.equal(roomy(1400).height, roomy(2000).height);
});

test("a gate with its plate up fits in its row, so it never covers the next one", () => {
  for (const stage of [180, 300, 560, 900]) {
    for (const scale of [0.9, 1, 1.5]) {
      for (const spacing of ["roomy", "compact"] as const) {
        const r = layRows(stage, scale, spacing);
        assert.ok(r.open + r.plate < r.height, `${stage} ${scale} ${spacing}`);
      }
    }
  }
});

test("compact shows more rows and bigger text shows fewer", () => {
  assert.ok(layRows(400, 1, "compact").room > roomy(400).room);
  assert.ok(roomy(500, 1.5).room < roomy(500).room);
  assert.equal(roomy(2000, 1.5).open, 1.5 * roomy(2000).open);
});

test("even a stage without height has one row", () => {
  assert.equal(roomy(0).room, 1);
  assert.ok(roomy(0).height > 0);
});

test("a row's middle is where its gate and its stream meet", () => {
  const r = roomy(700);
  assert.equal(rowMiddle(r, 0), r.first + r.height / 2);
  assert.equal(rowMiddle(r, 3) - rowMiddle(r, 2), r.height);
});
