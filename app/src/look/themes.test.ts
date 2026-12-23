import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { contrast, distance, isHex } from "./colour.ts";
import { colours, faults, THEMES, themeOf, type Palette } from "./themes.ts";

const estuary = THEMES[0].light;
const breaks = (change: Partial<Palette>) => faults({ ...estuary, ...change }).join("\n");

test("eight themes, Estuary first, each with a name of its own", () => {
  assert.deepEqual(
    THEMES.map((t) => t.name),
    ["Estuary", "Polder", "Dusk", "Blueprint", "Glacier", "Peat", "Lagoon", "Ink"],
  );
  assert.equal(new Set(THEMES.map((t) => t.key)).size, 8);
});

for (const t of THEMES) {
  for (const mode of ["light", "dark"] as const) {
    test(`${t.name} ${mode}: readable, and its traffic colours can be told apart`, () => {
      for (const [role, hex] of Object.entries(t[mode])) assert.ok(isHex(hex), `${role} is ${hex}`);
      assert.deepEqual(faults(t[mode]), []);
      // Light means light water: a swapped pair would pass every contrast rule.
      assert.equal(contrast(t[mode].water, "#000000") > contrast(t[mode].water, "#FFFFFF"), mode === "light");
    });
  }
}

test("a palette that breaks a rule is reported by what is wrong with it", () => {
  assert.equal(breaks({}), "");
  assert.match(breaks({ ink: "#5C7078" }), /ink on water/);
  assert.match(breaks({ landSoft: "#A89C74" }), /soft ink on land/);
  assert.match(breaks({ down: "#8FC4DE" }), /down on water/);
  // The first sketch of Polder: a red gate next to an orange upload.
  assert.match(breaks({ up: "#B5590A", gate: "#BE1E2D" }), /up and gate/);
  // Told apart by most people, but not with red-green colour blindness.
  assert.match(breaks({ up: "#A06A00", gate: "#5B7A00" }), /up and gate/);
});

test("a stream has three shades of the download colour, all of them readable", () => {
  for (const t of THEMES) {
    for (const mode of ["light", "dark"] as const) {
      const c = colours(t[mode]);
      const at = `${t.name} ${mode}`;
      assert.equal(c.downs.length, 3);
      assert.equal(c.downs[0], t[mode].down);
      for (let i = 0; i < 3; i++) {
        assert.ok(contrast(c.downs[i], c.water) >= 3, `${at}: shade ${i} on water`);
        assert.ok(contrast(c.onDowns[i], c.downs[i]) >= 4.5, `${at}: text on shade ${i}`);
        for (let j = 0; j < i; j++) {
          assert.ok(distance(c.downs[i], c.downs[j], "normal") >= 4, `${at}: shades ${i} and ${j} look the same`);
        }
      }
      assert.ok(contrast(c.onUp, c.up) >= 4.5, `${at}: text on up`);
      assert.ok(contrast(c.onGate, c.gate) >= 4.5, `${at}: text on gate`);
    }
  }
});

test("an unknown theme falls back to Estuary", () => {
  assert.equal(themeOf("dusk").name, "Dusk");
  assert.equal(themeOf("no-such-theme").name, "Estuary");
});

test("themes.ts is the only file that names a colour", () => {
  const src = new URL("../", import.meta.url);
  const files = readdirSync(src, { recursive: true, encoding: "utf8" })
    .map((f) => f.replaceAll("\\", "/"))
    .filter((f) => /\.(tsx?|css)$/.test(f) && !/\.test\.ts$|^demo\/|^look\/themes\.ts$/.test(f));
  assert.ok(files.includes("style/base.css") && files.includes("picture/paint.ts") && files.includes("look/look.ts"));
  // Black and white are what masks and the contrast rules count with.
  const colour = /#(?!0{6}\b|F{6}\b)(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})\b|\b(?:rgb|hsl|hwb|lab|lch|oklab|oklch|color)a?\((?!0 0 0)\s*[\d.]/gi;
  const found = files.flatMap((f) => {
    const code = readFileSync(new URL(f, src), "utf8").replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|\s)\/\/.*$/gm, "$1");
    return [...code.matchAll(colour)].map((m) => `${f}: ${m[0]}`);
  });
  assert.deepEqual(found, []);
});
