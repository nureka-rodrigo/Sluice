// The limits as Solid signals, and the Tauri calls around them.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { blockDidNothing, capDidNothing, changeFailed, limitOf, promptFailed } from "./limits.ts";
import { waitingText } from "./schedule.ts";
import { showToast } from "./toastStore.ts";
import type { Elevated, LimitChange, LimitsReply } from "./types";

/** The service's answer, or `null` while it cannot say. */
export const [limits, setLimits] = createSignal<LimitsReply | null>(null);
/**
 * Whether any app was limited when the service last answered. Kept while it
 * does not answer: that is when the user needs to hear that blocks stay.
 */
export const [hasRules, setHasRules] = createSignal(false);
/** The app being changed (or `"prompt"`), or `null`. One change at a time. */
export const [pending, setPending] = createSignal<string | null>(null);

export async function refreshLimits(): Promise<void> {
  try {
    const reply = await invoke<LimitsReply>("limits_list");
    setLimits(reply);
    setHasRules(reply.rules.length > 0);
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
      change.kind === "prompt" ? promptFailed(result) : changeFailed(name, change.kind, result);
    if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
    await refreshLimits();
    // Accepted and still not in effect: say why, wherever it was pressed.
    if ((change.kind === "block" || change.kind === "cap") && result.result === "done") {
      const didNothing = change.kind === "block" ? blockDidNothing : capDidNothing;
      const why = didNothing(limits(), change.app);
      if (why) showToast(why, "error");
      // Accepted and waiting for its hours: nothing changes now.
      const rule = limitOf(limits(), change.app);
      if (rule?.waiting && rule.schedule) showToast(waitingText(rule.schedule), "info");
    }
  } finally {
    setPending(null);
  }
}
