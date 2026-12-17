import { test } from "node:test";
import assert from "node:assert/strict";

/** A stand-in for `window` with a Map-backed localStorage, or one that throws. */
function fakeWindow(initial: Record<string, string>, blocked = false) {
  const data = new Map(Object.entries(initial));
  const guard = <T>(f: () => T) => () => {
    if (blocked) throw new Error("storage is blocked");
    return f();
  };
  (globalThis as { window?: unknown }).window = {
    localStorage: {
      getItem: (k: string) => guard(() => data.get(k) ?? null)(),
      setItem: (k: string, v: string) => guard(() => void data.set(k, v))(),
    },
  };
  return data;
}

test("the saved choice is read, and unknown or blocked storage means expanded", async () => {
  const { DRAWER_KEY, readCollapsed } = await import("./drawerStore.ts");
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

test("setCollapsed saves the choice, and survives blocked storage", async () => {
  const data = fakeWindow({});
  const { DRAWER_KEY, collapsed, setCollapsed } = await import("./drawerStore.ts");
  setCollapsed(true);
  assert.equal(collapsed(), true);
  assert.equal(data.get(DRAWER_KEY), "collapsed");
  setCollapsed(false);
  assert.equal(data.get(DRAWER_KEY), "expanded");

  fakeWindow({}, true);
  setCollapsed(true);
  assert.equal(collapsed(), true, "the choice still applies for this session");
});
