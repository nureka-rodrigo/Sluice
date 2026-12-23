import { test } from "node:test";
import assert from "node:assert/strict";
import { contrast, distance, fromOklch, isHex, mix, oklch, readableOn } from "./colour.ts";

const near = (got: number, want: number, by: number) =>
  assert.ok(Math.abs(got - want) <= by, `${got} is not within ${by} of ${want}`);

test("contrast follows WCAG and does not depend on the order", () => {
  near(contrast("#000000", "#ffffff"), 21, 0.001);
  assert.equal(contrast("#0B639C", "#0B639C"), 1);
  near(contrast("#10242F", "#E4F1F6"), 13.84, 0.01);
  assert.equal(contrast("#E4F1F6", "#10242F"), contrast("#10242F", "#E4F1F6"));
});

// The wanted values come from a separate palette validator, so a slip in this file's matrices shows.
test("distance tells how far apart two colours look, also with colour blindness", () => {
  near(distance("#A0005B", "#C4650F", "normal"), 22.2, 0.1);
  near(distance("#A0005B", "#0B639C", "deutan"), 12, 0.1);
  near(distance("#AC2162", "#2B50C7", "protan"), 16.9, 0.1);
  assert.equal(distance("#A0005B", "#A0005B", "normal"), 0);
});

test("a colour survives the way to OKLCH and back", () => {
  for (const hex of ["#0B639C", "#C4650F", "#A0005B", "#E4F1F6", "#28251A", "#808080"]) {
    const { l, c, h } = oklch(hex);
    assert.equal(fromOklch(l, c, h), hex);
  }
});

test("a colour no screen can show loses chroma, not its hue or lightness", () => {
  const hex = fromOklch(0.6, 0.4, 145);
  assert.ok(isHex(hex));
  const got = oklch(hex);
  near(got.l, 0.6, 0.02);
  near(got.h, 145, 4);
  assert.ok(got.c < 0.4);
});

test("mix goes from the first colour to the second", () => {
  assert.equal(mix("#0B639C", "#E4F1F6", 0), "#0B639C");
  assert.equal(mix("#0B639C", "#E4F1F6", 1), "#E4F1F6");
  const l = oklch(mix("#0B639C", "#E4F1F6", 0.5)).l;
  assert.ok(l > oklch("#0B639C").l && l < oklch("#E4F1F6").l);
});

test("readableOn takes the first colour that can be read, else black or white", () => {
  assert.equal(readableOn("#0B639C", ["#E4F1F6", "#10242F"]), "#E4F1F6");
  assert.equal(readableOn("#E4F1F6", ["#FFFFFF", "#10242F"]), "#10242F");
  // Neither candidate can be read on a mid grey.
  const last = readableOn("#7A7A7A", ["#8A8A8A", "#6A6A6A"]);
  assert.ok(contrast(last, "#7A7A7A") >= 4.5);
});

test("isHex accepts six digits only", () => {
  assert.ok(isHex("#0b639c"));
  for (const bad of ["0B639C", "#fff", "#0B639G", "red", "", null, 7]) assert.equal(isHex(bad), false, String(bad));
});
