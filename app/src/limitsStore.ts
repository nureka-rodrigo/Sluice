// The limits as Solid signals, and the Tauri calls around them.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { blockDidNothing, capDidNothing, changeFailed, limitOf, lockdownFailed, promptFailed } from "./limits.ts";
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

/** What the service last said of a lockdown. Kept while it does not answer:
 * the network stays cut off then. */
export const [lockdown, setLockdown] = createSignal({ lockdown: false, lockdown_active: false });
/** Whether the question before cutting off is showing. */
export const [confirmLockdown, setConfirmLockdown] = createSignal(false);

export async function refreshLimits(): Promise<void> {
  try {
    const reply = await invoke<LimitsReply>("limits_list");
    setLimits(reply);
    setHasRules(reply.rules.length > 0);
    setLockdown({ lockdown: reply.lockdown === true, lockdown_active: reply.lockdown_active === true });
  } catch {
    setLimits(null);
  }
}

/** Make one change. `also` is added to what is said when it went through, as
 * only one message shows at a time. */
export async function changeLimit(change: LimitChange, name: string, also?: string): Promise<void> {
  if (pending() !== null) return;
  setPending(change.kind === "prompt" || change.kind === "lockdown" ? change.kind : change.app);
  try {
    const result = await invoke<Elevated>("limits_change", { change }).catch(
      (): Elevated => ({ result: "failed", code: 0 }),
    );
    const message =
      change.kind === "prompt"
        ? promptFailed(result)
        : change.kind === "lockdown"
          ? lockdownFailed(change.on, result)
          : changeFailed(name, change.kind, result);
    if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
    await refreshLimits();
    if (result.result !== "done") return;
    if (change.kind === "lockdown" && change.on && !limits()?.lockdown_active) {
      showToast(limits()?.problem ?? "Cutting off the network is not in effect.", "error");
    }
    // Accepted and still not in effect: say why, wherever it was pressed. A
    // limit that waits for its hours or amount changes nothing now either.
    let why: string | null = null;
    let waits: string | null = null;
    if (change.kind === "block" || change.kind === "cap") {
      const didNothing = change.kind === "block" ? blockDidNothing : capDidNothing;
      why = didNothing(limits(), change.app);
      const rule = limitOf(limits(), change.app);
      if (rule?.waiting) waits = waitingText(rule);
    }
    const said = [why ?? waits, also].filter(Boolean).join(" ");
    if (said) showToast(said, why ? "error" : "info");
  } finally {
    setPending(null);
  }
}
