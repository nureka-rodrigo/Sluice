import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dress } from "./dress.ts";
import { DEFAULT_LOOK, resolve } from "./look.ts";

const windows = { dark: false, lessMotion: false, contrastTheme: false };

test("the page gets every colour of the theme, the fonts and the text size", () => {
  const style = dress(resolve({ ...DEFAULT_LOOK, size: 125 }, windows));
  assert.equal(style["--water"], "#E4F1F6");
  assert.equal(style["--land"], "#F5EACB");
  assert.equal(style["--water-soft"], "#46606D");
  assert.equal(style["--land-line"], "#D9C99B");
  assert.equal(style["--gate"], "#A0005B");
  assert.equal(style["--down"], "#0B639C");
  assert.match(style["--text-font"], /Geologica/);
  assert.match(style["--display-font"], /Ysabeau Office/);
  assert.equal(style["font-size"], "17.5px");
  for (const [name, value] of Object.entries(style)) assert.ok(value && !/undefined|NaN/.test(value), name);
});

// The files are named in CSS, so a renamed font would only show as a silent fallback.
test("every bundled font file is declared, and comes with its licence", () => {
  const css = readFileSync(new URL("./fonts.css", import.meta.url), "utf8");
  const files = [...css.matchAll(/assets\/fonts\/([\w-]+)\.woff2/g)].map((m) => m[1]);
  assert.equal(files.length, 10);
  for (const file of files) {
    const at = (name: string) => new URL(`../assets/fonts/${name}`, import.meta.url);
    assert.equal(readFileSync(at(`${file}.woff2`)).subarray(0, 4).toString(), "wOF2", file);
    assert.match(readFileSync(at(`OFL-${file.split("-")[0]}.txt`), "utf8"), /SIL OPEN FONT LICENSE Version 1\.1/);
  }
  const families = new Set([...css.matchAll(/font-family: "([^"]+)"/g)].map((m) => m[1]));
  assert.deepEqual([...families].sort(), ["Atkinson Hyperlegible Next", "Geologica", "Ysabeau Office"]);
});
