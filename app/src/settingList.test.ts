import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { findSettings, matchesSetting, SETTINGS, type SettingId } from "./settingList.ts";

const ids = Object.keys(SETTINGS) as SettingId[];

test("without anything typed every setting is on show", () => {
  for (const id of ids) assert.ok(matchesSetting(id, "  "), id);
});

test("a setting is found by its name, the name of its part and the words people use for it", () => {
  assert.ok(matchesSetting("tray", "window is closed"));
  assert.ok(matchesSetting("tray", "Tray"));
  assert.ok(matchesSetting("new_app", "notifications"));
  assert.ok(matchesSetting("wifi", "wi-fi"));
  assert.ok(matchesSetting("wifi", "wifi"));
});

test("every word that was typed has to begin a word of the setting", () => {
  assert.ok(matchesSetting("size", "text si"));
  assert.ok(!matchesSetting("size", "text speed"));
  // "ray" is in "tray", and nobody who types it means that.
  assert.ok(!matchesSetting("tray", "ray"));
});

test("what is called so comes before what only has to do with it", () => {
  assert.equal(findSettings("theme")[0], "theme");
  assert.equal(findSettings("dark")[0], "theme");
  assert.equal(findSettings("notif")[0], "notifications");
  assert.equal(findSettings("update")[0], "update");
  assert.equal(findSettings("uac")[0], "prompt");
});

test("the name of a part finds the part and not all that is in it", () => {
  assert.deepEqual(findSettings("notifications"), ["notifications"]);
});

test("nothing typed finds nothing to go to", () => {
  assert.deepEqual(findSettings(""), []);
  assert.deepEqual(findSettings("qqq"), []);
});

test("each setting has a place in the page, and each place a setting", () => {
  const src = new URL(".", import.meta.url);
  const files = ["", "views/"].flatMap((dir) =>
    readdirSync(new URL(`./${dir}`, src))
      .filter((f) => f.endsWith(".tsx"))
      .map((f) => readFileSync(new URL(`./${dir}${f}`, src), "utf8")),
  );
  const placed = new Set(files.flatMap((text) => [...text.matchAll(/\bsetting="([a-z_]+)"/g)].map((m) => m[1])));
  assert.deepEqual([...placed].sort(), [...ids].sort());
});

test("no name has a semicolon", () => {
  for (const id of ids) assert.ok(!SETTINGS[id].label.includes(";"), id);
});
