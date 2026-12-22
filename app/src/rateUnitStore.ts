// The speed unit as a Solid signal, and the browser storage around it.
import { invoke } from "@tauri-apps/api/core";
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

/** The tray writes speeds with no window open, so the Rust side keeps the unit too. */
function tellTray(unit: RateUnit): void {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    invoke("prefs_set_rate_unit", { unit }).catch(() => {});
  }
}
// A unit chosen before the tray existed.
tellTray(rateUnit());

export function chooseRateUnit(unit: RateUnit): void {
  setRateUnitSignal(unit);
  saveRateUnit(storage(), unit);
  tellTray(unit);
}
