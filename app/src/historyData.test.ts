import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appsCsv,
  bucketSecs,
  bucketsCsv,
  viewJson,
  bucketTime,
  csvField,
  exportName,
  hostsCsv,
  kindsCsv,
  monthQuery,
  todayQuery,
  rangeQuery,
  replySeries,
  totals,
  trafficQuery,
  recentWindow,
  rangeSecs,
  windowQuery,
  utcOffsetSecs,
  NO_FILTER,
} from "./historyData.ts";
import type { HistoryReply, TrafficReply } from "./types";

// Local-time dates, so the tests hold in any time zone.
const NOW = new Date(2026, 11, 18, 15, 42, 17);

const REPLY: HistoryReply = {
  buckets: [
    { start: 0, up: 10, down: 100 },
    { start: 60, up: 20, down: 0 },
  ],
  apps: [
    { app: "C:\\a.exe", name: "A", up: 30, down: 100 },
    { app: "", name: "Other", up: 0, down: 0 },
  ],
};

test("minute ranges end now and start on a whole bucket", () => {
  for (const id of ["1h", "24h", "7d"] as const) {
    const q = rangeQuery(id, NOW);
    assert.equal(q.end, Math.floor(NOW.getTime() / 1000));
    assert.equal(q.bucket_secs, bucketSecs(id));
    assert.equal(q.start % q.bucket_secs, 0);
    assert.ok(q.end - q.start >= { "1h": 3600, "24h": 86400, "7d": 604800 }[id]);
    assert.ok(q.end - q.start < { "1h": 3600, "24h": 86400, "7d": 604800 }[id] + q.bucket_secs);
    assert.equal(q.app, null);
    assert.equal(q.utc_offset_secs, utcOffsetSecs(NOW));
  }
});

test("a range can be narrowed to one app", () => {
  assert.equal(rangeQuery("24h", NOW, "C:\\a.exe").app, "C:\\a.exe");
});

test("day ranges start at local noon so many local days are covered, today included", () => {
  const q30 = rangeQuery("30d", NOW);
  const start = new Date(q30.start * 1000);
  assert.equal(start.getHours(), 12);
  assert.equal(start.getDate(), new Date(2026, 10, 19).getDate()); // 29 days before Dec 18
  assert.equal(q30.bucket_secs, 86400);
  const year = new Date(rangeQuery("1y", NOW).start * 1000);
  assert.equal(year.getFullYear(), 2025);
  assert.equal(year.getMonth(), 11);
  assert.equal(year.getDate(), 19);
});

test("the month query starts at noon on the 1st", () => {
  const q = monthQuery(NOW);
  const start = new Date(q.start * 1000);
  assert.deepEqual([start.getFullYear(), start.getMonth(), start.getDate(), start.getHours()], [2026, 11, 1, 12]);
  assert.equal(q.bucket_secs, 86400);
  assert.equal(q.end, Math.floor(NOW.getTime() / 1000));
});

test("the month and today's query work at any hour, the morning of the 1st included", () => {
  for (const now of [new Date(2026, 11, 1, 0, 0, 0), new Date(2026, 11, 1, 8, 5), new Date(2026, 11, 1, 23, 59)]) {
    for (const q of [monthQuery(now), todayQuery(now)]) {
      // The service turns down a query that ends before it starts.
      assert.ok(q.end > q.start, now.toString());
      assert.ok(q.end <= q.start + 86400, "one day at most");
      assert.equal(new Date(q.start * 1000).toDateString(), now.toDateString());
    }
  }
});

test("today's query is one local day", () => {
  const q = todayQuery(NOW);
  assert.equal(new Date(q.start * 1000).toDateString(), NOW.toDateString());
  assert.equal(q.bucket_secs, 86400);
  assert.equal(q.app, null);
});

test("totals add every bucket", () => {
  assert.deepEqual(totals(REPLY), { up: 30, down: 100 });
  assert.deepEqual(totals({ buckets: [], apps: [] }), { up: 0, down: 0 });
});

test("series are bucket averages in bits per second", () => {
  const s = replySeries(REPLY, 60);
  assert.deepEqual(s.t, [0, 60]);
  assert.deepEqual(s.down, [(100 * 8) / 60, 0]);
  assert.deepEqual(s.up, [(10 * 8) / 60, (20 * 8) / 60]);
});

test("bucket times are local, with a time of day only below a day", () => {
  const unix = new Date(2026, 11, 18, 9, 5).getTime() / 1000;
  assert.equal(bucketTime(unix, 300), "2026-12-18 09:05");
  assert.equal(bucketTime(unix, 86400), "2026-12-18");
});

test("csv fields are quoted when needed", () => {
  assert.equal(csvField("plain"), "plain");
  assert.equal(csvField("a,b"), '"a,b"');
  assert.equal(csvField('say "hi"'), '"say ""hi"""');
  assert.equal(csvField("two\nlines"), '"two\nlines"');
});

test("csv fields that look like formulas stay text", () => {
  for (const evil of ["=1+1", "+1", "-1", "@SUM(A1)", "\tx"]) {
    assert.ok(csvField(evil).startsWith("'") || csvField(evil).startsWith('"\''), evil);
  }
  assert.equal(csvField("C:\\Program Files\\a.exe"), "C:\\Program Files\\a.exe");
});

test("the bucket csv is in bytes, down first", () => {
  const lines = bucketsCsv({ buckets: [{ start: new Date(2026, 11, 18).getTime() / 1000, up: 7, down: 9 }], apps: [] }, 86400)
    .split("\r\n");
  assert.deepEqual(lines, ["start,down_bytes,up_bytes", "2026-12-18,9,7", ""]);
});

test("the app csv lists every app", () => {
  const lines = appsCsv(REPLY).split("\r\n");
  assert.deepEqual(lines, ["app,name,down_bytes,up_bytes", "C:\\a.exe,A,100,30", ",Other,0,0", ""]);
});

test("export names say what, which range and when", () => {
  assert.equal(exportName("usage", "7d", NOW), "sluice-usage-7d-2026-12-18.csv");
  assert.equal(exportName("apps", "1y", new Date(2026, 0, 5)), "sluice-apps-1y-2026-01-05.csv");
});

test("the 5 minute range is five or six one-minute buckets ending now", () => {
  const q = rangeQuery("5m", NOW);
  assert.equal(q.bucket_secs, 60);
  assert.equal(q.end, Math.floor(NOW.getTime() / 1000));
  assert.equal(q.start % 60, 0);
  assert.ok(q.end - q.start >= 300 && q.end - q.start < 360);
});

test("a traffic request covers the same window as the range and carries the filter", () => {
  const q = trafficQuery("24h", NOW);
  const r = rangeQuery("24h", NOW);
  assert.deepEqual([q.start, q.end, q.bucket_secs, q.utc_offset_secs], [r.start, r.end, r.bucket_secs, r.utc_offset_secs]);
  assert.deepEqual(q.filter, NO_FILTER);
  const f = { apps: ["a.exe"], hosts: [], kinds: ["HTTPS"], scope: "local" as const };
  assert.deepEqual(trafficQuery("1h", NOW, f).filter, f);
});

const TRAFFIC: TrafficReply = {
  bucket_secs: 3600,
  buckets: REPLY.buckets,
  apps: REPLY.apps,
  hosts: [
    { host: "cdn.example.com", top_app: "C:\\a.exe", top_app_name: "A", up: 5, down: 500 },
    { host: "=evil", top_app: "", top_app_name: "", up: 0, down: 1 },
  ],
  kinds: [{ kind: "HTTPS", up: 5, down: 500 }],
  scopes: { internet: { up: 5, down: 500 }, local: { up: 0, down: 0 }, unclassified: { up: 0, down: 1 } },
};

test("a traffic reply draws and totals like a history reply", () => {
  assert.deepEqual(totals(TRAFFIC), { up: 30, down: 100 });
  // Bucket averages use the bucket the service used.
  assert.deepEqual(replySeries(TRAFFIC, 3600).down, [(100 * 8) / 3600, 0]);
});

test("hosts and traffic types export in bytes, formula-safe", () => {
  assert.equal(
    hostsCsv(TRAFFIC),
    "host,top_app,down_bytes,up_bytes\r\ncdn.example.com,A,500,5\r\n'=evil,,1,0\r\n",
  );
  assert.equal(kindsCsv(TRAFFIC), "traffic_type,down_bytes,up_bytes\r\nHTTPS,500,5\r\n");
});

test("export names cover the four lists", () => {
  for (const what of ["usage", "apps", "hosts", "types"] as const) {
    assert.equal(exportName(what, "7d", NOW), `sluice-${what}-7d-2026-12-18.csv`);
  }
});

test("the bucket still filling is averaged over the time that has passed in it", () => {
  const reply = { buckets: [{ start: 0, up: 0, down: 600 }, { start: 60, up: 0, down: 600 }] };
  // 30 s into the second bucket: 600 bytes in 30 s, not in 60 s.
  assert.deepEqual(replySeries(reply, 60, 90).down, [(600 * 8) / 60, (600 * 8) / 30]);
  // Early in a bucket the span is floored at 10 s.
  assert.equal(replySeries(reply, 60, 61).down[1], (600 * 8) / 10);
  // A bucket that is over keeps its full length; so does any when no time is given.
  assert.equal(replySeries(reply, 60, 500).down[1], (600 * 8) / 60);
  assert.equal(replySeries(reply, 60).down[1], (600 * 8) / 60);
});

test("a picked window asks for its own span with a bucket that fits", () => {
  const now = new Date(2026, 11, 18, 12, 0, 0);
  const nowS = Math.floor(now.getTime() / 1000);
  const closed = windowQuery(nowS - 7_200, nowS - 3_600, now);
  assert.deepEqual([closed.start, closed.end, closed.bucket_secs], [nowS - 7_200, nowS - 3_600, 60]);
  // An open window ends now, and a long one gets coarser buckets.
  const open = windowQuery(nowS - 3 * 86_400, null, now, { apps: ["a"], hosts: [], kinds: [], scope: null });
  assert.equal(open.end, nowS);
  assert.equal(open.bucket_secs, 1_800);
  assert.deepEqual(open.filter.apps, ["a"]);
  // Never an empty window.
  assert.equal(windowQuery(nowS, null, now).end, nowS + 60);
  assert.equal(exportName("usage", "selection", now), "sluice-usage-selection-2026-12-18.csv");
});

test("the fine graph covers the last five minutes of five-second buckets", () => {
  const reply = {
    bucket_secs: 5,
    buckets: Array.from({ length: 72 }, (_, i) => ({ start: 1_000 + i * 5, up: 1, down: 2 })),
  };
  const w = recentWindow(reply, rangeSecs("5m"))!;
  assert.equal(rangeSecs("5m"), 300);
  // The window ends where the newest bucket ends and is exactly five minutes long.
  assert.deepEqual(w.window, [1_060, 1_360]);
  assert.equal(w.buckets.length, 60);
  assert.equal(w.buckets[0].start, 1_060);
  assert.equal(w.buckets[59].start, 1_355);
  assert.equal(recentWindow({ bucket_secs: 5, buckets: [] }, 300), null);
});

test("a service that began counting a moment ago still gets the full five-minute axis", () => {
  const reply = {
    bucket_secs: 5,
    buckets: Array.from({ length: 24 }, (_, i) => ({ start: 10_000 + i * 5, up: 0, down: 1 })),
  };
  const w = recentWindow(reply, 300)!;
  // Two minutes of data, five minutes of axis: the left part stays empty.
  assert.equal(w.buckets.length, 24);
  assert.equal(w.window[1] - w.window[0], 300);
  assert.equal(w.window[0], 10_000 + 24 * 5 - 300);
});

test("a fine bucket still filling is not stretched over its whole length", () => {
  const reply = { buckets: [{ start: 100, up: 0, down: 500 }] };
  // 3 s into a 5 s bucket: averaged over 3 s.
  assert.equal(replySeries(reply, 5, 103).down[0], (500 * 8) / 3);
  // Right at its start: floored at half a bucket (2.5 s), not 10 s.
  assert.equal(replySeries(reply, 5, 100.5).down[0], (500 * 8) / 2.5);
  // A minute bucket keeps the 10 s floor.
  assert.equal(replySeries({ buckets: [{ start: 100, up: 0, down: 600 }] }, 60, 101).down[0], (600 * 8) / 10);
});

test("the whole view goes out as JSON, saying what was asked", () => {
  const reply = {
    bucket_secs: 60,
    buckets: [{ start: 1, up: 3, down: 4 }],
    apps: [],
    hosts: [],
    kinds: [{ kind: "DNS", up: 1, down: 2 }],
    scopes: {} as never,
  };
  const filter = { apps: ["a"], hosts: [], kinds: [], scope: null };
  const out = JSON.parse(viewJson(reply, filter));
  assert.deepEqual([out.start, out.end, out.bucket_secs], [1, 61, 60]);
  assert.deepEqual(out.filter, filter);
  assert.deepEqual(out.buckets, reply.buckets);
  assert.equal(out.types[0].kind, "DNS");
  assert.equal(exportName("all", "7d", new Date(2026, 0, 2)), "sluice-all-7d-2026-01-02.json");
});
