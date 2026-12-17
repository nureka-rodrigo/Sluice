import { test } from "node:test";
import assert from "node:assert/strict";
import { DRAWER_KEY, readCollapsed, saveCollapsed } from "./drawerStorage.ts";

/** A stand-in for `window` with a Map-backed localStorage, or one that throws. */
function fakeWindow(initial: Record<string, string>, blocked = false) {
  const data = new Map(Object.entries(initial));
  const check = () => {
    if (blocked) throw new Error("storage is blocked");
  };
  (globalThis as { window?: unknown }).window = {
    localStorage: {
      getItem: (k: string) => (check(), data.get(k) ?? null),
      setItem: (k: string, v: string) => (check(), void data.set(k, v)),
    },
  };
  return data;
}

test("the saved choice is read, and unknown or blocked storage means expanded", () => {
  fakeWindow({ [DRAWER_KEY]: "collapsed" });
  assert.equal(readCollapsed(), true);
  fakeWindow({ [DRAWER_KEY]: "expanded" });
  assert.equal(readCollapsed(), false);
  fakeWindow({ [DRAWER_KEY]: "garbage" });
  assert.equal(readCollapsed(), false);
  fakeWindow({});
  assert.equal(readCollapsed(), false);
  fakeWindow({ [DRAWER_KEY]: "collapsed" }, true);
  assert.equal(readCollapsed(), false);
});

test("saveCollapsed stores the choice and survives blocked storage", () => {
  const data = fakeWindow({});
  saveCollapsed(true);
  assert.equal(data.get(DRAWER_KEY), "collapsed");
  saveCollapsed(false);
  assert.equal(data.get(DRAWER_KEY), "expanded");
  fakeWindow({}, true);
  assert.doesNotThrow(() => saveCollapsed(true));
});
