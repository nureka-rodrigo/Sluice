// How speeds are written: bits per second (Mbps) or bytes per second (MB/s).
// Pure helpers, kept apart from the Solid signal so Node can test them.
import type { RateUnit } from "./format.ts";

export const RATE_UNIT_KEY = "sluice.rateUnit";

export interface RateUnitStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** Bits unless the saved text says bytes: the default is bits per second. */
export function parseRateUnit(raw: string | null): RateUnit {
  return raw === "bytes" ? "bytes" : "bits";
}

/** The saved unit. Missing or blocked storage means bits. */
export function readRateUnit(storage: RateUnitStorage | undefined): RateUnit {
  try {
    return parseRateUnit(storage?.getItem(RATE_UNIT_KEY) ?? null);
  } catch {
    return "bits";
  }
}

/** Remember the unit. Blocked storage is ignored: the choice then lasts until the app closes. */
export function saveRateUnit(storage: RateUnitStorage | undefined, unit: RateUnit): void {
  try {
    storage?.setItem(RATE_UNIT_KEY, unit);
  } catch {
    // The unit still applies for this session.
  }
}
