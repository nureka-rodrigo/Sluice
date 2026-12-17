import { test } from "node:test";
import assert from "node:assert/strict";
import { filterApps } from "./filter.ts";
import type { AppStat } from "./types.ts";

function app(path: string, name: string): AppStat {
  return { app: path, name, pids: [1], rate: { up_bps: 0, down_bps: 0 }, total: { up: 0, down: 0 } };
}

const chrome = app("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", "Chrome");
const steam = app("C:\\Program Files (x86)\\Steam\\steam.exe", "Steam");
const valorant = app("C:\\Riot Games\\VALORANT\\live\\VALORANT.exe", "VALORANT");
const apps = [chrome, steam, valorant];

test("matches a name fragment", () => {
  assert.deepEqual(filterApps(apps, "chr"), [chrome]);
});

test("is case-insensitive", () => {
  assert.deepEqual(filterApps(apps, "STEAM"), [steam]);
});

test("a blank query returns the apps unchanged", () => {
  assert.equal(filterApps(apps, ""), apps);
  assert.equal(filterApps(apps, "  "), apps);
});

test("matches a path fragment", () => {
  assert.deepEqual(filterApps(apps, "riot games"), [valorant]);
});

test("trims the query", () => {
  assert.deepEqual(filterApps(apps, "  steam "), [steam]);
});

test("no match gives an empty list", () => {
  assert.deepEqual(filterApps(apps, "zzz"), []);
});
