import { test } from "node:test";
import assert from "node:assert/strict";
import { formatBytes, formatClock, formatPct, formatRate } from "./format.ts";

test("formatRate shows bits per second", () => {
  const cases: [number, string][] = [
    [0, "0 bps"],
    [124, "992 bps"],
    [125, "1.0 Kbps"],
    [12_400, "99.2 Kbps"],
    [12_500, "100 Kbps"],
    [1_550_000, "12.4 Mbps"],
    [125_000_000, "1.0 Gbps"],
    [156_250, "1.3 Mbps"],
  ];
  for (const [bytes, text] of cases) assert.equal(formatRate(bytes), text);
});

test("formatClock is local, 24-hour and zero-padded", () => {
  assert.equal(formatClock(new Date(2026, 11, 17, 9, 5).getTime()), "09:05");
  assert.equal(formatClock(new Date(2026, 11, 17, 23, 59).getTime()), "23:59");
});

test("formatPct has one decimal", () => {
  assert.equal(formatPct(0.4), "0.4%");
  assert.equal(formatPct(12), "12.0%");
});

test("formatBytes is unchanged", () => {
  assert.equal(formatBytes(1000), "1.0 KB");
  assert.equal(formatBytes(999), "999 B");
  assert.equal(formatBytes(1_250_000), "1.3 MB");
  assert.equal(formatBytes(1150), "1.1 KB");
  assert.equal(formatBytes(1450), "1.4 KB");
  assert.equal(formatBytes(2050), "2.0 KB");
});

test("formatRate in bytes keeps the byte rate and uses B/s units", () => {
  const cases: [number, string][] = [
    [0, "0 B/s"],
    [124, "124 B/s"],
    [125_000, "125 KB/s"],
    [1_000_000, "1.0 MB/s"],
    [12_500_000, "12.5 MB/s"],
    [2_500_000_000, "2.5 GB/s"],
  ];
  for (const [bytes, want] of cases) assert.equal(formatRate(bytes, "bytes"), want);
});

test("formatRate defaults to bits, and the same speed reads 8 times larger in bits", () => {
  assert.equal(formatRate(125_000), "1.0 Mbps");
  assert.equal(formatRate(125_000, "bits"), "1.0 Mbps");
  assert.equal(formatRate(125_000, "bytes"), "125 KB/s");
});
