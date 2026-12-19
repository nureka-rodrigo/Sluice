import { test } from "node:test";
import assert from "node:assert/strict";
import { clearSaved, parseSaved, preferenceOf, readSaved, resolveTheme, saveTheme, THEME_KEY, toggleTheme } from "./theme.ts";

test("parseSaved accepts only light and dark", () => {
  assert.equal(parseSaved("light"), "light");
  assert.equal(parseSaved("dark"), "dark");
  assert.equal(parseSaved("blue"), null);
  assert.equal(parseSaved(""), null);
  assert.equal(parseSaved(null), null);
});

test("resolveTheme: a saved choice wins, else the system", () => {
  assert.equal(resolveTheme(null, true), "dark");
  assert.equal(resolveTheme(null, false), "light");
  assert.equal(resolveTheme("light", true), "light");
  assert.equal(resolveTheme("dark", false), "dark");
});

test("toggleTheme flips the scheme", () => {
  assert.equal(toggleTheme("dark"), "light");
  assert.equal(toggleTheme("light"), "dark");
});

test("saveTheme and readSaved round-trip through storage", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
  assert.equal(readSaved(storage), null);
  saveTheme(storage, "light");
  assert.equal(data.get(THEME_KEY), "light");
  assert.equal(readSaved(storage), "light");
  data.set(THEME_KEY, "garbage");
  assert.equal(readSaved(storage), null);
});

test("unavailable storage means nothing saved, and saving does not throw", () => {
  const broken = {
    getItem: (): string | null => {
      throw new Error("denied");
    },
    setItem: (): void => {
      throw new Error("denied");
    },
  };
  assert.equal(readSaved(broken), null);
  assert.doesNotThrow(() => saveTheme(broken, "dark"));
  assert.equal(readSaved(undefined), null);
  assert.doesNotThrow(() => saveTheme(undefined, "dark"));
});

test("preferenceOf: nothing saved means follow Windows", () => {
  assert.equal(preferenceOf(null), "system");
  assert.equal(preferenceOf("light"), "light");
  assert.equal(preferenceOf("dark"), "dark");
});

test("clearSaved removes the choice, so the theme follows Windows again", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
  saveTheme(storage, "dark");
  assert.equal(readSaved(storage), "dark");
  clearSaved(storage);
  assert.equal(readSaved(storage), null);
  assert.equal(data.has(THEME_KEY), false);
});

test("clearSaved ignores storage that throws, has no removeItem, or is missing", () => {
  const throwing = {
    getItem: (): string | null => null,
    setItem: (): void => {},
    removeItem: (): void => {
      throw new Error("denied");
    },
  };
  const bare = { getItem: (): string | null => null, setItem: (): void => {} };
  assert.doesNotThrow(() => clearSaved(throwing));
  assert.doesNotThrow(() => clearSaved(bare));
  assert.doesNotThrow(() => clearSaved(undefined));
});
