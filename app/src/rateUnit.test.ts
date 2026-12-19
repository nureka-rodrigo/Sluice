import { test } from "node:test";
import assert from "node:assert/strict";
import { parseRateUnit, RATE_UNIT_KEY, readRateUnit, saveRateUnit } from "./rateUnit.ts";

test("parseRateUnit accepts only bits and bytes, and anything else means bits", () => {
  assert.equal(parseRateUnit("bits"), "bits");
  assert.equal(parseRateUnit("bytes"), "bytes");
  assert.equal(parseRateUnit("Bytes"), "bits");
  assert.equal(parseRateUnit(""), "bits");
  assert.equal(parseRateUnit(null), "bits");
});

test("saveRateUnit and readRateUnit round-trip through storage", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
  assert.equal(readRateUnit(storage), "bits");
  saveRateUnit(storage, "bytes");
  assert.equal(data.get(RATE_UNIT_KEY), "bytes");
  assert.equal(readRateUnit(storage), "bytes");
  data.set(RATE_UNIT_KEY, "garbage");
  assert.equal(readRateUnit(storage), "bits");
});

test("unavailable storage means bits, and saving does not throw", () => {
  const broken = {
    getItem: (): string | null => {
      throw new Error("denied");
    },
    setItem: (): void => {
      throw new Error("denied");
    },
  };
  assert.equal(readRateUnit(broken), "bits");
  assert.doesNotThrow(() => saveRateUnit(broken, "bytes"));
  assert.equal(readRateUnit(undefined), "bits");
  assert.doesNotThrow(() => saveRateUnit(undefined, "bytes"));
});
