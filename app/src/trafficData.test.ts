import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appItems,
  barPct,
  chipText,
  chipsKey,
  downPct,
  filterOf,
  hostItems,
  kindItems,
  largest,
  matching,
  scopeBars,
  selectedKeys,
  sharePct,
  toggleChip,
  type Chip,
} from "./trafficData.ts";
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

const chip = (dim: Chip["dim"], key: string, label = key): Chip => ({ dim, key, label });

test("clicking a row twice adds then removes its chip", () => {
  const a = chip("app", "C:\\a.exe", "A");
  const once = toggleChip([], a);
  assert.deepEqual(once, [a]);
  assert.deepEqual(toggleChip(once, a), []);
  // The same key in another list is a different chip.
  assert.equal(toggleChip(once, chip("host", "C:\\a.exe")).length, 2);
});

test("a scope replaces the other scope; the others add up", () => {
  let chips = toggleChip([], chip("scope", "internet", "Internet"));
  chips = toggleChip(chips, chip("host", "example.com"));
  chips = toggleChip(chips, chip("scope", "local", "Local network"));
  assert.deepEqual(chips.map((c) => c.key), ["example.com", "local"]);
});

test("a list stops taking chips at the service's cap", () => {
  let chips: Chip[] = [];
  for (let i = 0; i < 40; i++) chips = toggleChip(chips, chip("host", `h${i}`));
  assert.equal(chips.length, 32);
  // A chip of another list still goes in, and a full list can still drop one.
  assert.equal(toggleChip(chips, chip("app", "x")).length, 33);
  assert.equal(toggleChip(chips, chip("host", "h0")).length, 31);
});

test("chips become the request filter", () => {
  const chips = [chip("app", "a"), chip("host", "h1"), chip("host", "h2"), chip("kind", "HTTPS"), chip("scope", "local")];
  assert.deepEqual(filterOf(chips), { apps: ["a"], hosts: ["h1", "h2"], kinds: ["HTTPS"], scope: "local" });
  assert.deepEqual(filterOf([]), { apps: [], hosts: [], kinds: [], scope: null });
});

test("the chips' key changes with the filter and not with the order", () => {
  const a = chip("app", "a");
  const h = chip("host", "h");
  assert.equal(chipsKey([a, h]), chipsKey([h, a]));
  assert.notEqual(chipsKey([a]), chipsKey([a, h]));
  assert.equal(chipsKey([]), "");
});

test("a list marks its own chips only, and a chip says what it filters", () => {
  const chips = [chip("app", "a"), chip("host", "h")];
  assert.deepEqual([...selectedKeys(chips, "host")], ["h"]);
  assert.deepEqual([...selectedKeys(chips, "kind")], []);
  assert.equal(chipText(chip("host", "h", "example.com")), "Host: example.com");
  assert.equal(chipText(chip("scope", "local", "Local network")), "Network: Local network");
});
