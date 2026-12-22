// The data plan's standing as a Solid signal, read from the app's Rust side.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import type { PlanStatus } from "./types";

/** How the cycle in progress stands. `null` with no plan, and in a plain browser. */
export const [planStatus, setPlanStatus] = createSignal<PlanStatus | null>(null);

/** Read it again. A service that cannot answer leaves the last reading up. */
export async function readPlanStatus(inTauri: boolean): Promise<void> {
  if (!inTauri) return;
  try {
    setPlanStatus(await invoke<PlanStatus | null>("plan_status"));
  } catch {
    // The month card says when the service is gone.
  }
}
