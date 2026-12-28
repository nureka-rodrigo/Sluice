import { test } from "node:test";
import assert from "node:assert/strict";
import { distance } from "../look/colour.ts";
import { THEMES } from "../look/themes.ts";
import { mapShades } from "./shades.ts";

test("the shades can be told apart in every theme, also with red-green colour blindness", () => {
  for (const t of THEMES) {
    for (const mode of ["light", "dark"] as const) {
      const shades = mapShades(t[mode]);
      assert.equal(shades.length, 5);
      assert.equal(shades[0], t[mode].land);
      for (const sight of ["normal", "protan", "deutan"] as const) {
        for (let i = 1; i < shades.length; i++) {
          const far = distance(shades[i], shades[i - 1], sight);
          assert.ok(far >= 8, `${t.name} ${mode}, ${sight}: shades ${i - 1} and ${i} are ${far.toFixed(1)} apart`);
        }
      }
    }
  }
});
