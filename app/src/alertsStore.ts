// The alerts as Solid signals. The app's Rust side decides which there are.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { keepRows } from "./alerts";
import { demoAlerts } from "./demo";
import { showToast } from "./toastStore.ts";
import type { Alert } from "./types";

/** How often the list is read again. */
const EVERY_MS = 15_000;

/** Newest first. */
export const [alerts, setAlerts] = createSignal<Alert[]>([]);
/** Programs whose unusual uploads are not told. */
export const [muted, setMuted] = createSignal<string[]>([]);
/** The dialog with every alert, opened by the bell. */
export const [alertsOpen, setAlertsOpen] = createSignal(false);

async function read(): Promise<void> {
  try {
    const next = await invoke<Alert[]>("alerts_list");
    setAlerts((prev) => keepRows(prev, next));
    setMuted(await invoke<string[]>("alerts_muted"));
  } catch {
    // The list stays as it was.
  }
}

let demo = false;

/** Read the alerts now and as long as the screen lives. Returns the way to stop. */
export function watchAlerts(inTauri: boolean): () => void {
  if (!inTauri) {
    demo = true;
    setAlerts(demoAlerts());
    return () => {};
  }
  void read();
  const timer = setInterval(() => void read(), EVERY_MS);
  return () => clearInterval(timer);
}

async function change(command: string, args: Record<string, unknown>, inDemo: () => void): Promise<void> {
  if (demo) return inDemo();
  try {
    await invoke(command, args);
  } catch {
    showToast("Could not change the alerts.", "error");
  }
  await read();
}

export const ignoreAlert = (id: number) =>
  change("alert_ignore", { id }, () => setAlerts((all) => all.filter((a) => a.id !== id)));

export const clearAlerts = () =>
  change("alerts_clear", { shown: alerts()[0]?.id ?? 0 }, () => setAlerts([]));

export const muteApp = (app: string) =>
  change("alert_mute", { app }, () =>
    setAlerts((all) => all.filter((a) => a.kind !== "unusual_upload" || a.app !== app)),
  );

export const unmuteProgram = (program: string) =>
  change("alert_unmute", { program }, () => setMuted((all) => all.filter((m) => m !== program)));
