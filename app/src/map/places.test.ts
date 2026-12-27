import { test } from "node:test";
import assert from "node:assert/strict";
import type { Countries } from "../lists.ts";
import type { Connection, TrafficHost } from "../types";
import { busiestHosts, mergeSpots, placesNow, placesPast, shadeOf, shadeSteps } from "./places.ts";

const num = (ip: string) => ip.split(".").reduce((n, p) => n * 256 + Number(p), 0);
const LIST: Countries = {
  v4: {
    starts: Uint32Array.from([num("192.0.2.0"), num("203.0.113.0")]),
    ends: Uint32Array.from([num("192.0.2.255"), num("203.0.113.255")]),
    codes: ["IE", "US"],
  },
  v6: { starts: new BigUint64Array(), ends: new BigUint64Array(), codes: [] },
};

const conn = (change: Partial<Connection>): Connection => ({
  app: "a.exe",
  name: "A",
  pid: 1,
  transport: "tcp",
  state: "established",
  local_port: 1,
  remote_ip: "192.0.2.1",
  remote_port: 443,
  host: null,
  scope: "internet",
  rate: { up_bps: 10, down_bps: 100 },
  first_seen_ms: 0,
  before_start: false,
  ...change,
});

test("open connections are added up by country", () => {
  const { by, unknown } = placesNow([
    conn({ country: "IE" }),
    conn({ country: "IE", rate: { up_bps: 0, down_bps: 0 } }),
    conn({ country: "US" }),
    conn({ remote_ip: "198.51.100.1" }),
    // None of these leads anywhere on the map.
    conn({ scope: "local", remote_ip: "192.168.1.2" }),
    conn({ state: "listening", remote_ip: null, scope: null }),
    conn({ state: "closed", country: "IE" }),
  ]);
  assert.deepEqual(Object.fromEntries(by), { IE: { count: 2, down: 100, up: 10 }, US: { count: 1, down: 100, up: 10 } });
  assert.deepEqual(unknown, { count: 1, down: 100, up: 10 });
});

const host = (name: string, change: Partial<TrafficHost> = {}): TrafficHost => ({
  host: name,
  ip: null,
  scope: "internet",
  top_app: "",
  top_app_name: "",
  up: 1,
  down: 9,
  ...change,
});

test("past traffic goes by the address of its host, or by the host when that is one", () => {
  const hosts = [
    host("cdn.example.com", { ip: "192.0.2.7" }),
    host("192.0.2.8"),
    host("203.0.113.4", { up: 0, down: 5 }),
    host("old.example.com"),
    host("(not attributed)", { scope: null }),
    host("nas.local", { scope: "local" }),
  ];
  const { by, unknown, hostsOf } = placesPast(hosts, LIST);
  assert.deepEqual(Object.fromEntries(by), { IE: { count: 2, down: 18, up: 2 }, US: { count: 1, down: 5, up: 0 } });
  assert.deepEqual(unknown, { count: 2, down: 18, up: 2 });
  assert.deepEqual(hostsOf.get("IE"), ["cdn.example.com", "192.0.2.8"]);
});

test("a request for many hosts takes the busiest that fit in it", () => {
  assert.deepEqual(busiestHosts(["a", "b", "c"], 2, 1_000), ["a", "b"]);
  // Counted in bytes, with the quotes and the comma each takes.
  assert.deepEqual(busiestHosts(["aaaa", "bbbb", "cccc"], 500, 15), ["aaaa", "bbbb"]);
  assert.deepEqual(busiestHosts(["ü".repeat(4), "b"], 500, 10), ["b"]);
});

test("four shades, ten times apart, with round amounts", () => {
  assert.deepEqual(shadeSteps(3_400_000_000), [10_000_000, 100_000_000, 1_000_000_000]);
  assert.deepEqual(shadeSteps(1_000_000_000), [10_000_000, 100_000_000, 1_000_000_000]);
  // Hardly anything moved: no steps of less than a kilobyte.
  assert.deepEqual(shadeSteps(12), [1_000, 10_000, 100_000]);
  const steps = shadeSteps(3_400_000_000);
  assert.deepEqual([0, 1, 9_999_999, 10_000_000, 100_000_000, 3_400_000_000].map((n) => shadeOf(n, steps)), [0, 1, 1, 2, 3, 4]);
});

test("numbers that would overlap are one, and part when there is room", () => {
  const spots = [
    { code: "NL", x: 100, y: 100 },
    { code: "BE", x: 98, y: 106 },
    { code: "US", x: 20, y: 120 },
  ];
  const near = mergeSpots(spots, 1, 20);
  assert.deepEqual(near.map((s) => s.codes), [["US"], ["BE", "NL"]]);
  assert.deepEqual([near[1].x, near[1].y], [99, 103]);
  assert.deepEqual(mergeSpots(spots, 4, 20).map((s) => s.codes), [["US"], ["BE"], ["NL"]]);
});

test("what is merged does not depend on the order it comes in, and nothing overlaps after it", () => {
  const spots = Array.from({ length: 60 }, (_, i) => ({ code: `C${i}`, x: (i * 37) % 100, y: (i * 53) % 60 }));
  const out = mergeSpots(spots, 1, 14);
  assert.deepEqual(mergeSpots([...spots].reverse(), 1, 14), out);
  assert.equal(out.reduce((n, s) => n + s.codes.length, 0), 60);
  for (const a of out) for (const b of out) if (a !== b) assert.ok(Math.hypot(a.x - b.x, a.y - b.y) >= 14);
});
