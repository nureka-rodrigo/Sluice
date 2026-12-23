// The Sluice service in Windows' eyes, and the buttons that set it up, start or stop it.
import { invoke } from "@tauri-apps/api/core";
import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { keepFocus } from "./focus.ts";
import { connected, status } from "./liveStore.ts";
import { bannerFor, type Banner } from "./serviceBanner.ts";
import { clearsResult, type ServiceAction } from "./settings.ts";
import type { Elevated, ElevatedAction, ServiceState } from "./types";

/** `null` until it is known. */
export const [service, setService] = createSignal<ServiceState | null>(null);
/** The run in progress, its admin prompt included. */
export const [busy, setBusy] = createSignal<ElevatedAction | null>(null);
/** How the last run ended and which button it was, until the service changes. */
export const [last, setLast] = createSignal<{ action: ServiceAction; result: Elevated } | null>(null);

const EVERY_MS = 2000;
// True from a click until its run and the look after it are done.
let settling = false;

async function look(): Promise<void> {
  const next = await invoke<ServiceState>("service_state").catch((): ServiceState => "unknown");
  if (clearsResult(settling, service(), next)) setLast(null);
  setService(next);
}

/** Runs one of the service's own commands as administrator. A second click while one runs does nothing. */
export async function act(action: ElevatedAction, shown: ServiceAction, backToIt = keepFocus()): Promise<void> {
  if (busy() !== null) return;
  setBusy(action);
  setLast(null);
  settling = true;
  const result = await invoke<Elevated>("run_service_action", { action }).catch(
    (): Elevated => ({ result: "failed", code: 0 }),
  );
  if (result.result !== "done") setLast({ action: shown, result });
  setBusy(null);
  // Looked at before anything can clear the message of this run.
  await look();
  settling = false;
  backToIt();
}

/** Why there is no traffic to see and what can be done, or `null` while there is. */
export function serviceNote(): Banner | null {
  const run = busy();
  const ended = last();
  return bannerFor({
    status: status(),
    service: service(),
    busy: run === "setup" || run === "start" ? run : null,
    last: ended && (ended.action === "setup" || ended.action === "start") ? { action: ended.action, result: ended.result } : null,
  });
}

/** Keeps up with it for as long as the calling component lives. `watched` is whether a screen shows it. */
export function followServiceState(watched: () => boolean): void {
  onMount(() => {
    void look();
    const timer = setInterval(() => {
      if (!connected() || watched()) void look();
    }, EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });
  // A look can find it starting just before it answers, and then nobody looks again.
  createEffect(() => {
    if (connected()) void look();
  });
}
