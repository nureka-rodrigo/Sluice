import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appsCsv,
  bucketsCsv,
  viewJson,
  bucketTime,
  csvField,
  exportName,
  hostsCsv,
  kindsCsv,
  monthQuery,
  todayQuery,
  totals,
  trafficQuery,
  rangeSecs,
  refreshMs,
  windowQuery,
  utcOffsetSecs,
  NO_FILTER,
  onLocalDays,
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
    const q = trafficQuery(id, NOW);
    assert.equal(q.end, Math.floor(NOW.getTime() / 1000));
    assert.equal(q.bucket_secs, { "1h": 60, "24h": 300, "7d": 3600 }[id]);
    assert.equal(q.start % q.bucket_secs, 0);
    assert.ok(q.end - q.start >= { "1h": 3600, "24h": 86400, "7d": 604800 }[id]);
    assert.ok(q.end - q.start < { "1h": 3600, "24h": 86400, "7d": 604800 }[id] + q.bucket_secs);
    assert.equal(q.utc_offset_secs, utcOffsetSecs(NOW));
  }
});

test("day ranges start at local noon so many local days are covered, today included", () => {
  const q30 = trafficQuery("30d", NOW);
  const start = new Date(q30.start * 1000);
  assert.equal(start.getHours(), 12);
  assert.equal(start.getDate(), new Date(2026, 10, 19).getDate()); // 29 days before Dec 18
  assert.equal(q30.bucket_secs, 86400);
  const year = new Date(trafficQuery("1y", NOW).start * 1000);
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
  const q = trafficQuery("5m", NOW);
  assert.equal(q.bucket_secs, 60);
  assert.equal(q.end, Math.floor(NOW.getTime() / 1000));
  assert.equal(q.start % 60, 0);
  assert.ok(q.end - q.start >= 300 && q.end - q.start < 360);
});

test("a long time is read again less often, as nobody sees a second of it", () => {
  assert.equal(refreshMs(rangeSecs("5m")), 2_000);
  assert.equal(refreshMs(rangeSecs("1h")), 2_000);
  assert.equal(refreshMs(rangeSecs("24h")), 48_000);
  assert.equal(refreshMs(rangeSecs("1y")), 60_000);
});

test("a request carries the filter, and has none unless told", () => {
  assert.deepEqual(trafficQuery("24h", NOW).filter, NO_FILTER);
  const f = { apps: ["a.exe"], hosts: [], kinds: ["HTTPS"], scope: "local" as const };
  assert.deepEqual(trafficQuery("1h", NOW, f).filter, f);
});

const TRAFFIC: TrafficReply = {
  bucket_secs: 3600,
  buckets: REPLY.buckets,
  apps: REPLY.apps,
  hosts: [
    { host: "cdn.example.com", ip: "203.0.113.9", scope: "internet", top_app: "C:\\a.exe", top_app_name: "A", up: 5, down: 500 },
    { host: "=evil", ip: null, scope: null, top_app: "", top_app_name: "", up: 0, down: 1 },
  ],
  kinds: [{ kind: "HTTPS", up: 5, down: 500 }],
  scopes: { internet: { up: 5, down: 500 }, local: { up: 0, down: 0 }, unclassified: { up: 0, down: 1 } },
};

test("hosts go out as JSON without their address", () => {
  const out = JSON.parse(viewJson(TRAFFIC, NO_FILTER));
  assert.deepEqual(out.hosts[0], { host: "cdn.example.com", top_app: "C:\\a.exe", top_app_name: "A", up: 5, down: 500 });
});

test("a traffic reply adds up like a history reply", () => {
  assert.deepEqual(totals(TRAFFIC), { up: 30, down: 100 });
  // Bucket averages use the bucket the service used.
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

/** Runs `check` as if this PC stood in another place. */
function inZone(zone: string, check: () => void) {
  const was = process.env.TZ;
  process.env.TZ = zone;
  try {
    check();
  } finally {
    if (was === undefined) delete process.env.TZ;
    else process.env.TZ = was;
  }
}

test("days are those of the calendar on both sides of a clock change", () => {
  inZone("Europe/Berlin", () => {
    const at = (month: number, day: number, hour = 0) => new Date(2026, month - 1, day, hour).getTime() / 1000;
    // The service counts all of them with the offset of now.
    const winter = [at(6, 8, 1), at(6, 9, 1), at(12, 22), at(12, 23)].map((start) => ({ start, up: 1, down: 1 }));
    assert.deepEqual(onLocalDays({ buckets: winter }, 86_400).buckets.map((b) => b.start), [at(6, 8), at(6, 9), at(12, 22), at(12, 23)]);
    const summer = [new Date(2025, 9, 26, 23).getTime() / 1000, at(4, 5)].map((start) => ({ start, up: 1, down: 1 }));
    assert.deepEqual(onLocalDays({ buckets: summer }, 86_400).buckets.map((b) => bucketTime(b.start, 86_400)), ["2025-10-27", "2026-04-05"]);
    // Hours are what they are.
    const hours = { buckets: [{ start: at(6, 8, 1), up: 1, down: 1 }] };
    assert.equal(onLocalDays(hours, 3_600), hours);
  });
});

test("a day picked long ago is asked for as that day, whatever the clocks did since", () => {
  inZone("Europe/Berlin", () => {
    const now = new Date(2026, 11, 23, 15);
    const [from, to] = [new Date(2026, 5, 8).getTime() / 1000, new Date(2026, 5, 9).getTime() / 1000];
    const q = windowQuery(from, to, now);
    // As the service counts it.
    const day = (t: number) => Math.floor((t + q.utc_offset_secs) / 86_400);
    assert.equal(bucketTime(day(q.start) * 86_400, 86_400), "2026-06-08");
    assert.equal(Math.ceil((q.end + q.utc_offset_secs) / 86_400) - day(q.start), 1);
    // What the service still has by the hour is asked for as it is.
    const recent = windowQuery(now.getTime() / 1000 - 5 * 86_400, now.getTime() / 1000 - 4 * 86_400, now);
    assert.equal(recent.start, now.getTime() / 1000 - 5 * 86_400);
  });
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
