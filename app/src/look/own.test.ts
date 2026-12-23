import { test } from "node:test";
import assert from "node:assert/strict";
import { contrast, fromOklch, oklch } from "./colour.ts";
import { ownPalette } from "./own.ts";
import { colours, faults } from "./themes.ts";

const modes = ["light", "dark"] as const;

test("whatever water and land are picked, the theme stays readable", () => {
  const picks: string[] = ["#000000", "#FFFFFF", "#808080", "#FF0000", "#00FF00", "#0000FF", "#FFFF00"];
  for (let h = 0; h < 360; h += 30) picks.push(fromOklch(0.6, 0.2, h), fromOklch(0.93, 0.04, h), fromOklch(0.25, 0.05, h));
  const broken: string[] = [];
  for (const water of picks) {
    for (const land of picks) {
      for (const mode of modes) {
        const p = ownPalette(water, land, mode);
        const wrong = faults(p);
        const c = colours(p);
        c.downs.forEach((d, i) => {
          if (contrast(d, c.water) < 3) wrong.push(`shade ${i} on water`);
          if (contrast(c.onDowns[i], d) < 4.5) wrong.push(`text on shade ${i}`);
        });
        if (wrong.length) broken.push(`${water} ${land} ${mode}: ${wrong.join(", ")}`);
      }
    }
  }
  assert.deepEqual(broken.slice(0, 5), []);
});

test("the picked hues are kept", () => {
  const water = fromOklch(0.6, 0.15, 150);
  const land = fromOklch(0.6, 0.15, 320);
  for (const mode of modes) {
    const p = ownPalette(water, land, mode);
    assert.ok(Math.abs(oklch(p.water).h - 150) < 8, `${mode} water ${oklch(p.water).h}`);
    assert.ok(Math.abs(oklch(p.land).h - 320) < 8, `${mode} land ${oklch(p.land).h}`);
  }
});

test("light stays light and dark stays dark", () => {
  assert.ok(oklch(ownPalette("#000000", "#000000", "light").water).l > 0.85);
  assert.ok(oklch(ownPalette("#FFFFFF", "#FFFFFF", "dark").water).l < 0.35);
});

test("water and land can always be told apart", () => {
  for (const mode of modes) {
    const p = ownPalette("#E4F1F6", "#E4F1F6", mode);
    assert.notEqual(p.water, p.land);
    assert.ok(contrast(p.water, p.land) >= 1.05, `${mode}: ${contrast(p.water, p.land)}`);
  }
});
