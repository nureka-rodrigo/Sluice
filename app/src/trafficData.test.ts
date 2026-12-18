import assert from "node:assert/strict";
import { test } from "node:test";
import { appItems, barPct, downPct, hostItems, kindItems, largest, matching, scopeBars, sharePct } from "./trafficData.ts";
import type { TrafficReply } from "./types";

const REPLY: TrafficReply = {
  bucket_secs: 60,
  buckets: [],
  apps: [
    { app: "C:\\steam.exe", name: "Steam", up: 10, down: 990 },
    { app: "", name: "Other", up: 1, down: 4 },
  ],
  hosts: [
    { host: "cdn.steam.com", top_app: "C:\\steam.exe", top_app_name: "Steam", up: 10, down: 900 },
    { host: "(not attributed)", top_app: "", top_app_name: "", up: 0, down: 5 },
  ],
  kinds: [{ kind: "HTTPS", up: 10, down: 900 }],
  scopes: { internet: { up: 10, down: 900 }, local: { up: 0, down: 90 }, unclassified: { up: 0, down: 5 } },
};

test("rows come out in the service's order, with the right keys and icons", () => {
  const apps = appItems(REPLY);
  assert.deepEqual(apps.map((a) => [a.key, a.iconApp]), [["C:\\steam.exe", "C:\\steam.exe"], ["", null]]);
  const hosts = hostItems(REPLY);
  assert.equal(hosts[0].sub, "Steam");
  assert.equal(hosts[0].iconApp, "C:\\steam.exe");
  assert.equal(hosts[1].iconApp, null);
  assert.deepEqual(kindItems(REPLY)[0], { key: "HTTPS", name: "HTTPS", sub: "", iconApp: null, up: 10, down: 900 });
});

test("search looks at the name, the app behind a host and the key", () => {
  const hosts = hostItems(REPLY);
  assert.equal(matching(hosts, "").length, 2);
  assert.deepEqual(matching(hosts, "CDN").map((h) => h.key), ["cdn.steam.com"]);
  assert.deepEqual(matching(hosts, "steam").map((h) => h.key), ["cdn.steam.com"]);
  assert.deepEqual(matching(appItems(REPLY), "steam.exe").map((a) => a.name), ["Steam"]);
  assert.equal(matching(hosts, "nothing").length, 0);
});

test("bars are scaled to the largest row and never vanish", () => {
  const apps = appItems(REPLY);
  const max = largest(apps);
  assert.equal(max, 1000);
  assert.equal(barPct(apps[0], max), 100);
  assert.equal(barPct(apps[1], max), 1); // 5 of 1000 is a sliver, not zero
  assert.equal(barPct({ up: 0, down: 0 }, max), 0);
  assert.equal(barPct(apps[0], 0), 0);
});

test("download and share percentages", () => {
  assert.equal(downPct({ up: 25, down: 75 }), 75);
  assert.equal(downPct({ up: 0, down: 0 }), 0);
  assert.equal(sharePct({ up: 25, down: 75 }, 400), 25);
  assert.equal(sharePct({ up: 1, down: 1 }, 0), 0);
});

test("the scope bars share one scale", () => {
  const bars = scopeBars(REPLY.scopes);
  assert.equal(bars.max, 910);
  assert.equal(barPct(bars.local, bars.max), (90 / 910) * 100);
});
