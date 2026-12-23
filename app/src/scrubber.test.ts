// What the strip needs to be usable by hand and by keyboard, read from its source and its styles.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (name: string) => readFileSync(new URL(name, import.meta.url), "utf8");
const rule = (css: string, selector: string) => css.split(`\n${selector} {`)[1]?.split("}")[0] ?? "";

test("the strip's handles are real sliders, and wide enough to hit", () => {
  const strip = read("./Scrubber.tsx");
  assert.equal(strip.match(/role="slider"/g)?.length, 2, "both ends, and all of the part");
  for (const attr of ["aria-valuemin", "aria-valuemax", "aria-valuenow", "aria-valuetext", "onKeyDown", "tabindex={0}"]) {
    assert.equal(strip.split(attr).length - 1, 2, attr);
  }
  const css = read("./style/history.css");
  assert.match(rule(css, ".scrub__handle"), /width: 24px/);
  assert.match(rule(css, ".scrub__track"), /touch-action: none/, "a stroke does not scroll the page");
});
