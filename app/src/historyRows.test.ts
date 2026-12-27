import { test } from "node:test";
import assert from "node:assert/strict";
import { askedFor, claimsOf, countText, rowsOf } from "./historyRows.ts";
import type { Chip } from "./trafficData.ts";
import type { TrafficReply } from "./types";

const svchost = "C:\\Windows\\System32\\svchost.exe";
const reply: Pick<TrafficReply, "apps" | "hosts" | "kinds"> = {
  apps: [
    { app: "chrome.exe", name: "Chrome", up: 10, down: 100 },
    { app: svchost, name: "Host Process", up: 0, down: 50 },
    { app: "idle.exe", name: "Idle", up: 0, down: 0 },
    { app: "", name: "Other", up: 1, down: 1 },
  ],
  hosts: [
    { host: "www.example.com", ip: "203.0.113.1", scope: "internet" as const, top_app: "chrome.exe", top_app_name: "Chrome", up: 1, down: 9 },
    { host: "update.example.net", ip: "203.0.113.2", scope: "internet" as const, top_app: svchost, top_app_name: "Host Process", up: 1, down: 8 },
    { host: "10.0.0.2", ip: null, scope: "local" as const, top_app: "", top_app_name: "", up: 1, down: 1 },
  ],
  kinds: [{ kind: "Web", up: 2, down: 5 }],
};
const chip = (dim: Chip["dim"], key: string): Chip => ({ dim, key, label: key });

test("apps by the names people know, without those that moved nothing", () => {
  assert.deepEqual(rowsOf(reply, "apps").map((r) => [r.key, r.name, r.iconApp]), [
    ["chrome.exe", "Chrome", "chrome.exe"],
    [svchost, "Windows services", svchost],
    ["", "Other apps", ""],
  ]);
});

test("a host says which app it was mostly, and that it is on a list", () => {
  const rows = rowsOf(reply, "hosts", (host) => host === "update.example.net");
  assert.deepEqual(rows.map((r) => [r.name, r.sub, r.warn ?? false, r.iconApp]), [
    ["www.example.com", "Chrome", false, "chrome.exe"],
    ["update.example.net", "On your list, Windows services", true, svchost],
    ["10.0.0.2", "", false, null],
  ]);
});

test("traffic without a known host says so in plain words, and is still filtered by its own name", () => {
  const none = { ...reply, hosts: [{ host: "(not attributed)", ip: null, scope: null, top_app: "chrome.exe", top_app_name: "Chrome", up: 1, down: 1 }] };
  assert.deepEqual(rowsOf(none, "hosts").map((r) => [r.key, r.name]), [["(not attributed)", "Host not known"]]);
});

test("a type of traffic is only its name", () => {
  assert.deepEqual(rowsOf(reply, "types"), [{ key: "Web", name: "Web", sub: "", iconApp: null, up: 2, down: 5 }]);
});

test("what is typed into Find narrows the picture like a filter", () => {
  const chips = [chip("app", "chrome.exe"), chip("scope", "internet")];
  assert.deepEqual(askedFor(chips, "hosts", null), { apps: ["chrome.exe"], hosts: [], kinds: [], scope: "internet" });
  assert.deepEqual(askedFor(chips, "hosts", ["a", "b"]).hosts, ["a", "b"]);
  // The list shows what is found, so that is what counts there.
  assert.deepEqual(askedFor(chips, "apps", ["b.exe"]).apps, ["b.exe"]);
  assert.deepEqual(askedFor(chips, "types", ["Web"]).kinds, ["Web"]);
  // Nothing found is no filter, and the service takes no more than 32 names.
  assert.deepEqual(askedFor(chips, "apps", []).apps, ["chrome.exe"]);
  assert.equal(askedFor([], "hosts", Array.from({ length: 50 }, (_, i) => `h${i}`)).hosts.length, 32);
});

test("what was picked out always has a row", () => {
  const rows = rowsOf(reply, "apps");
  const claims = claimsOf(rows, [chip("app", "gone.exe"), chip("app", "chrome.exe"), chip("host", "x")], "apps");
  assert.deepEqual(claims.map((c) => [c.app, c.weight, c.must]), [
    ["chrome.exe", 110, true],
    [svchost, 50, false],
    ["", 2, false],
    ["gone.exe", 0, true],
  ]);
  assert.equal(claims.at(-1)!.name, "gone.exe");
});

test("the line above the rows", () => {
  assert.equal(countText(12, "apps", false), "12 apps");
  assert.equal(countText(1, "hosts", false), "1 host");
  assert.equal(countText(5, "types", false), "5 types of traffic");
  assert.equal(countText(1, "types", false), "1 type of traffic");
  assert.equal(countText(3, "hosts", true), "3 found");
  assert.equal(countText(0, "hosts", true), "No host matches");
  assert.equal(countText(0, "types", true), "No type of traffic matches");
  assert.equal(countText(0, "apps", false), "");
});

const v4 = (from: string, to: string) => [from, to].map((ip) => ip.split(".").reduce((n, p) => n * 256 + Number(p), 0));
const [a, b] = v4("203.0.113.1", "203.0.113.1");
const COUNTRIES = { v4: { starts: [a], ends: [b], codes: ["IE"] }, v6: { starts: [], ends: [], codes: [] } };

test("countries are a list of their own, with what cannot be placed at its end", () => {
  const rows = rowsOf(reply, "countries", undefined, COUNTRIES);
  assert.deepEqual(rows.map((i) => [i.key, i.name, i.sub, i.down]), [["IE", "Ireland", "1 host", 9], ["", "Not known where", "", 8]]);
  assert.deepEqual(rowsOf(reply, "countries"), [], "without the country list there is nothing to say");
  assert.equal(countText(2, "countries", false), "2 countries");
});

test("a country is asked for by its hosts, always in the same order", () => {
  const chip = { dim: "country" as const, key: "IE", label: "Ireland" };
  const hostsIn = (code: string) => (code === "IE" ? ["b.example", "a.example"] : []);
  assert.deepEqual(askedFor([chip], "apps", null, hostsIn).hosts, ["a.example", "b.example"]);
  const own = { dim: "host" as const, key: "c.example", label: "c.example" };
  assert.deepEqual(askedFor([chip, own], "apps", null, hostsIn).hosts, ["a.example", "b.example", "c.example"]);
  // Nothing there in this time, which is not the same as no filter.
  assert.deepEqual(askedFor([{ ...chip, key: "FR" }], "apps", null, hostsIn).hosts, [""]);
  assert.deepEqual(askedFor([], "countries", ["IE"], hostsIn).hosts, ["a.example", "b.example"]);
  assert.deepEqual(askedFor([own], "apps", null, hostsIn).hosts, ["c.example"]);
});
