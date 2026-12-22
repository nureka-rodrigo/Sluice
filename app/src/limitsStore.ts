// The limits as Solid signals, and the Tauri calls around them.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { changeFailed, promptFailed } from "./limits.ts";
import { showToast } from "./toastStore.ts";
import type { Elevated, LimitChange, LimitsReply } from "./types";

/** The service's answer, or `null` while it cannot say. */
export const [limits, setLimits] = createSignal<LimitsReply | null>(null);
/** The app being changed (or `"prompt"`), or `null`. One change at a time. */
export const [pending, setPending] = createSignal<string | null>(null);

export async function refreshLimits(): Promise<void> {
  try {
    setLimits(await invoke<LimitsReply>("limits_list"));
  } catch {
    setLimits(null);
  }
}

export async function changeLimit(change: LimitChange, name: string): Promise<void> {
  if (pending() !== null) return;
  setPending(change.kind === "prompt" ? "prompt" : change.app);
  try {
    const result = await invoke<Elevated>("limits_change", { change }).catch(
      (): Elevated => ({ result: "failed", code: 0 }),
    );
    const message =
      change.kind === "prompt" ? promptFailed(result) : changeFailed(name, change.kind === "block", result);
    if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
    await refreshLimits();
  } finally {
    setPending(null);
  }
}
