// The limits as Solid signals, and the Tauri calls around them.
import { invoke } from "@tauri-apps/api/core";
import { createEffect, createSignal, onCleanup } from "solid-js";
import { keepFocus } from "./focus.ts";
import { blockDidNothing, capDidNothing, changeFailed, limitOf, lockdownFailed, profileFailed, promptFailed, type LockdownView } from "./limits.ts";
import { connected } from "./liveStore.ts";
import { waitingText } from "./schedule.ts";
import { showToast } from "./toastStore.ts";
import type { Elevated, LimitChange, LimitsReply, LockdownRules } from "./types";

/** The service's answer, or `null` while it cannot say. */
export const [limits, setLimits] = createSignal<LimitsReply | null>(null);
/**
 * Whether any app was limited when the service last answered. Kept while it
 * does not answer: that is when the user needs to hear that blocks stay.
 */
export const [hasRules, setHasRules] = createSignal(false);
/** The app being changed (or `"prompt"`), or `null`. One change at a time. */
export const [pending, setPending] = createSignal<string | null>(null);

/** What is known of a lockdown. The rules are read from the system, so they are
 * known with the service stopped. */
export const [lockdown, setLockdown] = createSignal<LockdownView>({ chosen: null, rules: "off", problem: null });
/** Whether the question before cutting off is showing. */
export const [confirmLockdown, setConfirmLockdown] = createSignal(false);

let reads = 0;
let misses = 0;

export async function refreshLimits(): Promise<void> {
  const mine = ++reads;
  const [reply, rules] = await Promise.all([
    invoke<LimitsReply>("limits_list").catch(() => null),
    invoke<LockdownRules>("lockdown_state").catch(() => null),
  ]);
  // A newer one was asked since, maybe after a change that this one does not know of.
  if (mine !== reads) return;
  misses = reply ? 0 : misses + 1;
  // One that fails says nothing about the gates. They stay as they were until the next.
  if (misses === 1) return;
  setLimits(reply);
  if (reply) setHasRules(reply.rules.length > 0);
  setLockdown((was) => ({
    chosen: reply ? reply.lockdown === true : null,
    rules: rules ?? reply?.lockdown_state ?? was.rules,
    problem: reply?.problem ?? null,
  }));
}

/** Whether the network is cut off, for as long as the service cannot say. Without this there would be
 * no way back in the window until the service runs again. */
async function refreshCutOff(): Promise<void> {
  const rules = await invoke<LockdownRules>("lockdown_state").catch(() => null);
  if (!connected()) setLockdown((was) => ({ chosen: null, rules: rules ?? was.rules, problem: null }));
}

/** How often the limits are read, so that a change made elsewhere shows. */
const EVERY_MS = 5000;

/** Reads the limits for as long as the calling component lives. */
export function followLimits(): void {
  createEffect(() => {
    const read = connected() ? refreshLimits : refreshCutOff;
    if (!connected()) {
      reads += 1;
      setLimits(null);
    }
    void read();
    const timer = setInterval(() => void read(), EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });
}

/** Make one change. `also` is added to what is said when it went through, as
 * only one message shows at a time. `done` is for a change that simply worked. */
export async function changeLimit(
  change: LimitChange,
  name: string,
  also?: string,
  done?: { text: string; undo: () => void },
): Promise<boolean> {
  if (pending() !== null) return false;
  const backToIt = keepFocus();
  setPending("app" in change ? change.app : change.kind);
  try {
    const result = await invoke<Elevated>("limits_change", { change }).catch(
      (): Elevated => ({ result: "failed", code: 0 }),
    );
    const message =
      change.kind === "prompt" || change.kind === "block_new"
        ? promptFailed(result)
        : "name" in change
          ? profileFailed(change.name, change.kind, result)
        : change.kind === "lockdown"
          ? lockdownFailed(change.on, result)
          : changeFailed(name, change.kind, result);
    await refreshLimits();
    if ("name" in change) {
      if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
      else if (change.kind === "profile_apply") showToast(`Switched to ${change.name}.`, "info");
      return result.result === "done";
    }
    if (change.kind === "lockdown") {
      // A restore can fail to be saved and still have happened.
      const restored = !change.on && result.result === "failed" && lockdown().rules === "off";
      if (restored) showToast("The network is back, but Sluice could not save that.", "error");
      else if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
      else if (change.on && lockdown().rules !== "on") {
        showToast(lockdown().problem ?? "Cutting off the network is not in effect.", "error");
      }
      return result.result === "done";
    }
    if (message) showToast(message, result.result === "cancelled" ? "info" : "error");
    if (result.result !== "done") return false;
    // Accepted and still not in effect: say why, wherever it was pressed. A
    // limit that waits for its hours or amount changes nothing now either.
    let why: string | null = null;
    let waits: string | null = null;
    if (change.kind === "block" || change.kind === "cap" || change.kind === "set") {
      const blocks = change.kind === "set" ? change.limit.blocked : change.kind === "block";
      why = (blocks ? blockDidNothing : capDidNothing)(limits(), change.app);
      const rule = limitOf(limits(), change.app);
      if (rule?.waiting) waits = waitingText(rule);
    }
    // `done` says itself when the limit applies.
    const said = [why ?? done?.text ?? waits, also].filter(Boolean).join(" ");
    const undo = done && { label: "Undo", run: done.undo };
    if (said) showToast(said, why ? "error" : "info", undo);
    return true;
  } finally {
    setPending(null);
    backToIt();
  }
}
