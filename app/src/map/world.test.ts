import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { MAP } from "./project.ts";
import type { Outline } from "./places.ts";

const text = readFileSync(new URL("world.json", import.meta.url), "utf8");
const world = JSON.parse(text) as Outline[];
const at = new Map(world.map((o) => [o[0], o]));

/** Names that Intl has for what is no country with addresses of its own: old states, groups, tests and parts of others. */
const NO_COUNTRY = new Set(
  "AC AN BU CP CQ CS DD DG DY EA EU EZ FX HV IC NH QO RH SU TA TP UK UN VD XA XB YD YU ZR ZZ".split(" "),
);

test("the outlines stay small", () => {
  assert.ok(text.length <= 200_000, `${text.length} bytes`);
});

test("every country has a place, and none has two", () => {
  const names = new Intl.DisplayNames(["en"], { type: "region", fallback: "none" });
  const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
  const codes = letters.flatMap((a) => letters.map((b) => a + b)).filter((c) => names.of(c) !== undefined && !NO_COUNTRY.has(c));
  assert.ok(codes.length > 240, `${codes.length}`);
  assert.deepEqual(codes.filter((c) => !at.has(c)), []);
  assert.equal(at.size, world.length);
});

test("places are on the map, and outlines are nothing but steps", () => {
  for (const [code, x, y, size, d] of world) {
    assert.ok(x >= 0 && x <= MAP.width && y >= 0 && y <= MAP.height, `${code} at ${x}, ${y}`);
    assert.ok(size >= 0);
    assert.match(d, /^(M\d+ \d+l[-\d ]+z)*$/, `${code}`);
  }
});

test("parts far away that have a code of their own are not their country's", () => {
  // Guiana is on the other side of the ocean from France, whose number stands in France.
  assert.ok(at.get("GF")![1] < 3000 && at.get("FR")![1] > 3900);
  for (const code of ["GF", "RE", "SJ", "SG", "MT"]) assert.ok(at.get(code)![4].length > 0, code);
  // Nor is a neighbour of such a part one of them.
  for (const code of ["SR", "KN", "CW", "DM"]) assert.ok(at.get(code)![4].length > 0, code);
  // No outline at this scale, and still a place.
  for (const code of ["GI", "TK", "AQ"]) assert.equal(at.get(code)![3] < 5, true, code);
});

test("areas that nobody is agreed to own have no code", () => {
  assert.ok(at.get(null)![4].length > 0);
});
