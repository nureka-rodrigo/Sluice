import assert from "node:assert/strict";
import { test } from "node:test";
import { jumps, MOST_JUMPS } from "./jump.ts";

const app = (name: string, exe = name) => ({ app: `c:\\apps\\${exe.toLowerCase().replaceAll(" ", "")}.exe`, name });
const APPS = [app("Google Chrome", "chrome"), app("Dropbox"), app("Microsoft Outlook", "outlook"), app("Spotify"), app("Logitech Options")];
const named = (query: string, here: Parameters<typeof jumps>[2] = "now") => jumps(query, APPS, here).map((j) => j.label);

test("one letter is too little to go by", () => {
  assert.deepEqual(named("c"), []);
  assert.deepEqual(named(" c "), []);
});

test("an app is found by its name or its file", () => {
  assert.deepEqual(jumps("drop", APPS, "now"), [{ kind: "app", key: "c:\\apps\\dropbox.exe", label: "Dropbox", under: "App" }]);
  assert.equal(named("outlook.exe")[0], "Microsoft Outlook");
});

test("a screen is found by its name and by what is on it, but not from itself", () => {
  assert.equal(named("hist")[0], "History");
  assert.ok(named("alerts").includes("Log"));
  assert.ok(!named("hist", "history").includes("History"));
});

test("a setting says where it is", () => {
  const [theme] = jumps("theme", APPS, "now");
  assert.deepEqual(theme, { kind: "setting", key: "theme", label: "Theme", under: "Look" });
  assert.equal(jumps("block new", APPS, "now")[0].under, "Limits");
});

test("what begins with the typed letters comes first, whatever it is", () => {
  assert.equal(named("log")[0], "Log");
  assert.ok(named("log").includes("Logitech Options"));
  assert.equal(named("goo")[0], "Google Chrome");
  // A name that begins so comes before one that has a later word that does.
  assert.deepEqual(jumps("op", [app("Zebra Opener"), app("Opera")], "now").filter((j) => j.kind === "app").map((j) => j.label), ["Opera", "Zebra Opener"]);
});

test("two letters are not enough to go by what a name only has to do with", () => {
  assert.ok(!named("se").includes("Connections"));
  assert.ok(named("ser").includes("Connections"));
  assert.deepEqual(named("se"), ["Settings", "Network settings changed", "The service"]);
});

test("on Settings its own settings are not offered, as they are on the screen", () => {
  assert.deepEqual(named("weekly", "settings"), []);
  assert.ok(named("theme", "settings").includes("Theme"));
});

test("there are never more than fit", () => {
  const many = Array.from({ length: 40 }, (_, i) => app(`Set ${i}`));
  const found = jumps("se", many, "now");
  assert.equal(found.length, MOST_JUMPS);
  assert.ok(found.some((j) => j.label === "Settings"));
});
