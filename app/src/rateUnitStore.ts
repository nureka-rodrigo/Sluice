// The speed unit as a Solid signal, and the browser storage around it.
import { createSignal } from "solid-js";
import type { RateUnit } from "./format.ts";
import { readRateUnit, saveRateUnit } from "./rateUnit.ts";

function storage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

/** Bits per second by default. Every screen that shows a speed reads this, so a change shows at once. */
export const [rateUnit, setRateUnitSignal] = createSignal<RateUnit>(readRateUnit(storage()));

export function chooseRateUnit(unit: RateUnit): void {
  setRateUnitSignal(unit);
  saveRateUnit(storage(), unit);
}
