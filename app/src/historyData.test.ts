import assert from "node:assert/strict";
import { test } from "node:test";
import {
  appsCsv,
  bucketSecs,
  bucketsCsv,
  bucketTime,
  csvField,
  exportName,
  monthQuery,
  rangeQuery,
  replySeries,
  totals,
  utcOffsetSecs,
} from "./historyData.ts";
import type { HistoryReply } from "./types";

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

test("the month query works on the 1st itself", () => {
  const first = new Date(2026, 11, 1, 0, 5);
  const q = monthQuery(first);
  assert.ok(q.end <= q.start + 86400, "one day at most");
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
