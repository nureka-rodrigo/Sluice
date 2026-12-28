import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import type { Connection, HistoryReply, LimitsReply, RecentReply, TrafficQuery, TrafficReply, WholeLimit } from "../types";
import { createPc, NO_ANSWER } from "./pc.ts";
import { PROGRAMS } from "./programs.ts";
import { keyConnections } from "../connections.ts";
import { countryOf, parseCountries } from "../lists.ts";

const NOW = Date.UTC(2026, 11, 23, 14, 30);
const [CHROME, ONEDRIVE] = PROGRAMS.map((p) => p.app);

function sources(dir: URL): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory()
      ? sources(new URL(`${e.name}/`, dir))
      : /\.tsx?$/.test(e.name) && !e.name.includes(".test.")
        ? [readFileSync(new URL(e.name, dir), "utf8")]
        : [],
  );
}

// A command the demo does not know would leave a screen empty in the browser, and nobody would see why.
test("the demo answers every command the app calls", () => {
  const called = new Set(
    sources(new URL("../", import.meta.url)).flatMap((s) => [...s.matchAll(/invoke(?:<[^(]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1])),
  );
  assert.ok(called.size > 30, `only ${called.size} commands found`);
  const pc = createPc({ now: NOW });
  const args = { app: CHROME, apps: [CHROME], ip: "203.0.113.5", name: "hosts", id: 1, shown: 1, on: true, path: CHROME, program: "x", key: "x", offer: null, failed: false, unit: "bits", keep: true };
  const query = { start: NOW / 1000 - 300, end: NOW / 1000, bucket_secs: 60, utc_offset_secs: 0, app: null, filter: { apps: [], hosts: [], kinds: [], scope: null } };
  const change = { kind: "unblock", app: CHROME };
  const silent = [...called].filter((c) => pc.answer(c, { ...args, query, change, action: "start", plan: null }, NOW) === NO_ANSWER);
  assert.deepEqual(silent, []);
});

function traffic(pc: ReturnType<typeof createPc>, change: Partial<TrafficQuery["filter"]>, hours = 6): TrafficReply {
  const end = NOW / 1000;
  const filter = { apps: [], hosts: [], kinds: [], scope: null, ...change };
  return pc.answer("traffic_query", { query: { start: end - hours * 3600, end, bucket_secs: 300, utc_offset_secs: 0, filter } }, NOW) as TrafficReply;
}

test("made-up traffic adds up like the service's, under every filter", () => {
  const pc = createPc({ now: NOW });
  const host = traffic(pc, {}).hosts[0].host;
  for (const filter of [{}, { apps: [CHROME] }, { hosts: [host] }, { kinds: ["HTTPS"], scope: "internet" as const }]) {
    const r = traffic(pc, filter);
    assert.ok(r.streams.length > 0);
    r.buckets.forEach((b, i) => {
      assert.equal(r.streams.reduce((n, s) => n + s.up[i], 0), b.up);
      assert.equal(r.streams.reduce((n, s) => n + s.down[i], 0), b.down);
    });
  }
  const all = traffic(pc, {});
  const sum = (rows: { up: number; down: number }[]) => rows.reduce((n, r) => n + r.up + r.down, 0);
  assert.equal(sum(all.buckets), sum(all.apps));
  assert.equal(sum(all.buckets), sum(all.hosts));
  assert.equal(sum(all.buckets), sum(all.kinds));
});

test("a host has its address and its place as the service gives them", () => {
  const all = traffic(createPc({ now: NOW }), {}, 24).hosts;
  const host = (name: string) => all.find((h) => h.host === name)!;
  assert.deepEqual([host("en.wikipedia.org").ip, host("en.wikipedia.org").scope], ["198.51.100.61", "internet"]);
  assert.deepEqual([host("nas.local").ip, host("nas.local").scope], [null, "local"]);
  // Known by its address only, which says it all.
  assert.deepEqual([host("192.0.2.44").ip, host("192.0.2.44").scope], [null, "internet"]);
});

test("a time holds the same traffic however closely it is looked at", () => {
  const pc = createPc({ now: NOW });
  const midnight = Math.floor(NOW / 86_400_000) * 86_400 - 86_400;
  const all = (secs: number, bucket: number) => {
    const query = { start: midnight, end: midnight + secs, bucket_secs: bucket, utc_offset_secs: 0, app: null };
    return (pc.answer("history_query", { query }, NOW) as HistoryReply).buckets.reduce((n, b) => n + b.up + b.down, 0);
  };
  assert.ok(all(86_400, 86_400) > 1e9);
  assert.equal(all(86_400, 86_400), all(86_400, 3_600));
  assert.equal(all(86_400, 3_600), all(86_400, 300));
});

test("a day of minutes is there, and older times only by the hour and the day", () => {
  const pc = createPc({ now: NOW });
  const filter = { apps: [], hosts: [], kinds: [], scope: null };
  const bucket = (days: number) => {
    const query = { start: NOW / 1000 - days * 86_400 - 240, end: NOW / 1000, bucket_secs: 300, utc_offset_secs: 0, filter };
    return (pc.answer("traffic_query", { query }, NOW) as TrafficReply).bucket_secs;
  };
  assert.deepEqual([bucket(1), bucket(7), bucket(40)], [300, 3_600, 86_400]);
});

test("the last minutes lead up to the live numbers", () => {
  const pc = createPc({ now: NOW });
  const { rates } = pc.answer("recent_query", { rates: true }, NOW) as RecentReply;
  assert.ok(rates && rates.at.length === 360);
  const live = pc.snapshot(rates.at[359]);
  const chrome = rates.apps.find((a) => a.app === CHROME)!;
  assert.equal(chrome.down[359], live.apps.find((a) => a.app === CHROME)!.rate.down_bps);
});

test("the last minutes and the live numbers are of the same clock, one second after the other", () => {
  const pc = createPc({ now: NOW });
  const { rates } = pc.answer("recent_query", { rates: true }, NOW + 3_700) as RecentReply;
  assert.equal(rates!.at[359], NOW + 3_000, "the last second that is over");
  // A timer is never quite on time.
  assert.deepEqual([4_012, 4_996].map((ms) => pc.snapshot(NOW + ms).unix_ms), [NOW + 4_000, NOW + 5_000]);
});

test("a cap holds uploads back, a block stops an app, and undoing brings it back", () => {
  const pc = createPc({ now: NOW });
  const rate = (app: string, at: number) => pc.snapshot(at).apps.find((a) => a.app === app)?.rate ?? { up_bps: 0, down_bps: 0 };
  const change = (c: object, at: number) => pc.answer("limits_change", { change: c }, at);
  assert.ok(rate(CHROME, NOW).down_bps > 0);
  change({ kind: "block", app: CHROME }, NOW + 1000);
  assert.deepEqual(rate(CHROME, NOW + 2000), { up_bps: 0, down_bps: 0 });
  change({ kind: "unblock", app: CHROME }, NOW + 3000);
  assert.ok(rate(CHROME, NOW + 4000).down_bps > 0);
  change({ kind: "cap", app: ONEDRIVE, up_bps: 1000 }, NOW + 5000);
  assert.ok(rate(ONEDRIVE, NOW + 6000).up_bps <= 1000);
  change({ kind: "lockdown", on: true }, NOW + 7000);
  assert.equal(pc.snapshot(NOW + 8000).apps.reduce((n, a) => n + a.rate.down_bps + a.rate.up_bps, 0), 0);
  assert.equal((pc.answer("limits_list", {}, NOW + 8000) as LimitsReply).lockdown, true);
});

test("a whole limit is set in one change, and an empty one leaves nothing", () => {
  const pc = createPc({ now: NOW });
  const set = (limit: WholeLimit) => {
    pc.answer("limits_change", { change: { kind: "set", app: CHROME, limit } }, NOW);
    return (pc.answer("limits_list", {}, NOW) as LimitsReply).rules.find((r) => r.app === CHROME);
  };
  const quota = { bytes: 5e9, period: "day" } as const;
  const rule = set({ blocked: false, up_bps: 125_000, schedule: null, quota });
  assert.deepEqual([rule?.up_bps, rule?.quota, rule?.waiting, rule?.cap_active], [125_000, quota, true, false]);
  assert.equal(set({ blocked: true, up_bps: null, schedule: null, quota: null })?.active, true);
  assert.equal(set({ blocked: false, up_bps: null, schedule: null, quota: null }), undefined);
});

test("what was used today only grows, whatever is cut off", () => {
  const pc = createPc({ now: NOW });
  const start = Date.UTC(2026, 11, 23) / 1000;
  const query = { start, end: start + 86_400, bucket_secs: 86_400, utc_offset_secs: 0, app: null };
  const used = (at: number) => {
    const { apps } = pc.answer("history_query", { query }, at) as HistoryReply;
    return apps.reduce((n, a) => n + a.up + a.down, 0);
  };
  const before = used(NOW);
  pc.answer("limits_change", { change: { kind: "lockdown", on: true } }, NOW + 1000);
  const after = used(NOW + 2000);
  assert.ok(after >= before && after < before * 1.01, `${before} became ${after}`);
});

test("without the service nothing is known", () => {
  for (const scene of ["not_installed", "stopped", "mismatch"] as const) {
    const pc = createPc({ now: NOW, scene });
    assert.deepEqual(pc.answer("alerts_list", {}, NOW), []);
    for (const c of ["recent_query", "history_query", "traffic_query", "limits_list", "plan_status"]) {
      assert.throws(() => pc.answer(c, {}, NOW), (e) => e === "not running", `${c} while ${scene}`);
    }
  }
});

test("the made-up connections cover every kind of row", () => {
  const { rows } = createPc({ now: NOW }).connections(NOW);
  const has = (p: (c: Connection) => boolean) => assert.ok(rows.some(p), p.toString());
  has((c) => c.state === "listening" && c.remote_ip === null && c.scope === null);
  has((c) => c.state === "closed");
  has((c) => c.scope === "internet" && c.host !== null);
  has((c) => c.scope === "local" && c.host === null);
  has((c) => c.transport === "udp");
  has((c) => c.before_start);
  assert.equal(new Set(keyConnections(rows).map((k) => k.id)).size, rows.length);
});

test("the made-up country list is long enough to be taken, and places all but one address", async () => {
  const [v4, v6] = createPc({ now: NOW }).answer("list_fetch", { name: "countries" }, NOW) as [string, string];
  const list = await parseCountries(v4, v6);
  assert.ok(list.v4.codes.length >= 50_000 && list.v6.codes.length >= 10_000);
  const ips = new Set(PROGRAMS.flatMap((p) => p.flows).filter((f) => f.scope === "internet").map((f) => f.ip));
  assert.deepEqual([...ips].filter((ip) => countryOf(list, ip) === null), ["192.0.2.44"]);
  assert.ok(new Set([...ips].map((ip) => countryOf(list, ip))).size > 8);
});
