import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_LOOK, fontNames, forPopup, LOOK_KEY, OLD_THEME_KEY, parseLook, pcFontChoice, readLook, resolve, saveLook, themeWords, titleTint, trayLook, type Look } from "./look.ts";
import { ownPalette } from "./own.ts";
import { THEMES, themeOf } from "./themes.ts";

const windows = { dark: false, lessMotion: false, contrastTheme: false };
const kept = (o: object) => parseLook(JSON.stringify(o), null);

function storage(data: Record<string, string> = {}) {
  return {
    data,
    getItem: (k: string) => data[k] ?? null,
    setItem: (k: string, v: string) => void (data[k] = v),
    removeItem: (k: string) => void delete data[k],
  };
}

test("a first start shows the river in Estuary, light or dark like Windows", () => {
  const look = parseLook(null, null);
  assert.equal(look.picture, "river");
  assert.equal(look.theme, "estuary");
  assert.equal(look.mode, "windows");
  assert.equal(look.size, 100);
  assert.deepEqual(look, DEFAULT_LOOK);
});

test("what is saved comes back", () => {
  const look: Look = {
    theme: "own",
    own: { water: "#AABBCC", land: "#112233" },
    mode: "dark",
    picture: "table",
    font: "pc:Comic Sans MS",
    size: 125,
    spacing: "compact",
    bank: "icons",
    motion: "still",
  };
  const s = storage();
  saveLook(s, look);
  assert.deepEqual(readLook(s), look);
});

test("one bad value does not cost the others", () => {
  const look = kept({ theme: "neon", mode: "dark", picture: "pie", size: "big", motion: "calm", spacing: 4, own: { water: "red", land: "#112233" } });
  assert.deepEqual(look, { ...DEFAULT_LOOK, mode: "dark", motion: "calm", own: { ...DEFAULT_LOOK.own, land: "#112233" } });
  for (const raw of ["", "{", "null", "7", "[]", '"river"']) assert.deepEqual(parseLook(raw, null), DEFAULT_LOOK, raw);
});

test("text size stays between 90 and 150, in steps of 5", () => {
  assert.equal(kept({ size: 10 }).size, 90);
  assert.equal(kept({ size: 900 }).size, 150);
  assert.equal(kept({ size: 113 }).size, 115);
  assert.equal(kept({ size: null }).size, 100);
});

test("the light or dark choice of older versions is taken over once", () => {
  assert.equal(parseLook(null, "light").mode, "light");
  assert.equal(parseLook(null, "dark").mode, "dark");
  assert.equal(parseLook(null, "blue").mode, "windows");
  // A look saved since then wins.
  assert.equal(parseLook('{"mode":"windows"}', "dark").mode, "windows");
  const s = storage({ [OLD_THEME_KEY]: "dark" });
  saveLook(s, readLook(s));
  assert.equal(s.data[OLD_THEME_KEY], undefined);
  assert.equal(JSON.parse(s.data[LOOK_KEY]).mode, "dark");
});

test("a font from this PC must be a plain name, as it ends up in a style", () => {
  assert.equal(kept({ font: "pc:Segoe Print" }).font, "pc:Segoe Print");
  assert.equal(kept({ font: "pc:游ゴシック" }).font, "pc:游ゴシック");
  for (const bad of ["pc:", 'pc:A"; color: red', "pc:a\\b", "pc:a\nb", `pc:${"x".repeat(200)}`, "arial", 3]) {
    assert.equal(kept({ font: bad }).font, "sluice", String(bad).slice(0, 20));
  }
});

test("blocked storage gives the defaults and saving does not throw", () => {
  const denied = () => {
    throw new Error("denied");
  };
  const broken = { getItem: denied, setItem: denied, removeItem: denied };
  assert.deepEqual(readLook(broken), DEFAULT_LOOK);
  assert.doesNotThrow(() => saveLook(broken, DEFAULT_LOOK));
  assert.deepEqual(readLook(undefined), DEFAULT_LOOK);
});

test("light or dark follows Windows until one is picked", () => {
  assert.equal(resolve(DEFAULT_LOOK, windows).mode, "light");
  assert.equal(resolve(DEFAULT_LOOK, { ...windows, dark: true }).mode, "dark");
  assert.equal(resolve({ ...DEFAULT_LOOK, mode: "light" }, { ...windows, dark: true }).mode, "light");
});

test("the palette is the theme's, or worked out for an own theme", () => {
  const dusk = resolve({ ...DEFAULT_LOOK, theme: "dusk" }, windows);
  assert.equal(dusk.palette.water, themeOf("dusk").light.water);
  const own = { water: "#4070A0", land: "#A09040" };
  const mine = resolve({ ...DEFAULT_LOOK, theme: "own", own, mode: "dark" }, windows);
  assert.equal(mine.palette.gate, ownPalette(own.water, own.land, "dark").gate);
});

test("a Windows contrast theme gets the theme with the most contrast", () => {
  const ink = THEMES.find((t) => t.key === "ink")!;
  assert.equal(resolve(DEFAULT_LOOK, { ...windows, contrastTheme: true, dark: true }).palette.water, ink.dark.water);
  // Windows paints the page in its own colours then, so the picture has to go with those.
  const light = { ...DEFAULT_LOOK, mode: "light" as const };
  assert.equal(resolve(light, { ...windows, contrastTheme: true, dark: true }).mode, "dark");
});

test("motion follows Windows until one is picked", () => {
  const less = { ...windows, lessMotion: true };
  assert.equal(resolve(DEFAULT_LOOK, windows).motion, "full");
  assert.equal(resolve(DEFAULT_LOOK, less).motion, "still");
  assert.equal(resolve({ ...DEFAULT_LOOK, motion: "calm" }, less).motion, "calm");
});

test("every font choice names a family and ends in one that is always there", () => {
  for (const font of ["sluice", "windows", "legible", "mono", "pc:Segoe Print"]) {
    const { fonts } = resolve({ ...DEFAULT_LOOK, font }, windows);
    for (const family of [fonts.text, fonts.display]) assert.match(family, /, (sans-serif|monospace)$/, font);
  }
  assert.match(resolve({ ...DEFAULT_LOOK, font: "pc:Segoe Print" }, windows).fonts.text, /^"Segoe Print", /);
  assert.notEqual(resolve(DEFAULT_LOOK, windows).fonts.display, resolve(DEFAULT_LOOK, windows).fonts.text);
});

test("the bank shows names unless only icons were asked for", () => {
  assert.equal(parseLook(null, null).bank, "names");
  assert.equal(parseLook('{"bank":"icons"}', null).bank, "icons");
  assert.equal(parseLook('{"bank":"nothing"}', null).bank, "names");
});

test("a look is told by its theme and whether it is light or dark", () => {
  assert.equal(themeWords(DEFAULT_LOOK), "Estuary, light or dark as in Windows");
  assert.equal(themeWords({ ...DEFAULT_LOOK, theme: "dusk", mode: "dark" }), "Dusk, dark");
  assert.equal(themeWords({ ...DEFAULT_LOOK, theme: "own", mode: "light" }), "Your own colours, light");
});

test("the title bar is water, and is left to Windows under a contrast theme", () => {
  const dusk = { ...DEFAULT_LOOK, theme: "dusk", mode: "dark" as const };
  const { water, ink } = themeOf("dusk").dark;
  assert.deepEqual(titleTint(dusk, windows), { water, ink, dark: true });
  assert.equal(titleTint(DEFAULT_LOOK, windows)?.dark, false);
  assert.equal(titleTint(dusk, { ...windows, contrastTheme: true }), null);
});

test("the tray gets its colours for both taskbars, whatever the window shows", () => {
  const { light, dark } = themeOf("dusk");
  const want = { light: { down: light.down, up: light.up }, dark: { down: dark.down, up: dark.up }, size: 125 };
  assert.deepEqual(trayLook({ ...DEFAULT_LOOK, theme: "dusk", mode: "dark", size: 125 }), want);
  const own = { water: "#4070A0", land: "#A09040" };
  assert.equal(trayLook({ ...DEFAULT_LOOK, theme: "own", own }).dark.up, ownPalette(own.water, own.land, "dark").up);
});

test("the popup is too small for a table, and always has names", () => {
  assert.deepEqual(forPopup({ ...DEFAULT_LOOK, picture: "table", bank: "icons", size: 125 }), { ...DEFAULT_LOOK, picture: "bars", size: 125 });
  assert.equal(forPopup({ ...DEFAULT_LOOK, picture: "map" }).picture, "bars");
  assert.equal(forPopup({ ...DEFAULT_LOOK, picture: "chart" }).picture, "chart");
});

test("the fonts of this PC include the chosen one, even when it is gone", () => {
  const installed = ["Arial", "Georgia", "Verdana"];
  assert.deepEqual(fontNames(installed, "sluice"), installed);
  assert.deepEqual(fontNames(installed, pcFontChoice("Georgia")), installed);
  assert.deepEqual(fontNames(installed, pcFontChoice("Calibri")), ["Arial", "Calibri", "Georgia", "Verdana"]);
  assert.deepEqual(fontNames([], pcFontChoice("Calibri")), ["Calibri"]);
});
