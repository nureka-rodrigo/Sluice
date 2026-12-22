// The data plan's standing as a Solid signal, read from the app's Rust side.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import type { PlanStatus } from "./types";

/** How the cycle in progress stands. `null` with no plan, and in a plain browser. */
export const [planStatus, setPlanStatus] = createSignal<PlanStatus | null>(null);
/** The last read did not work, so the reading is an old one. */
export const [planStale, setPlanStale] = createSignal(false);

// Only the newest read counts: an older one may answer later.
let latest = 0;

export async function readPlanStatus(inTauri: boolean): Promise<void> {
  if (!inTauri) return;
  const mine = ++latest;
  try {
    const status = await invoke<PlanStatus | null>("plan_status");
    if (mine !== latest) return;
    setPlanStatus(status);
    setPlanStale(false);
  } catch {
    if (mine !== latest) return;
    setPlanStale(true);
    // A cycle that has ended says nothing about this one.
    const old = planStatus();
    if (old && Date.now() / 1000 >= old.end) setPlanStatus(null);
  }
}

/** After the plan was changed: the old reading is for the old plan. */
export function rereadPlanStatus(inTauri: boolean): void {
  setPlanStatus(null);
  void readPlanStatus(inTauri);
}
