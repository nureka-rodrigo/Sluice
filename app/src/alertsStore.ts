// The alerts as Solid signals. The app's Rust side decides which there are.
import { invoke } from "@tauri-apps/api/core";
import { createMemo, createRoot, createSignal } from "solid-js";
import { keepRows } from "./alerts";
import { showToast } from "./toastStore.ts";
import type { Alert } from "./types";
import { NOTHING_READ, parseRead, readAll, readOne, startReading, unread, type Read } from "./unread.ts";

/** How often the list is read again. */
const EVERY_MS = 15_000;

/** Newest first. */
export const [alerts, setAlerts] = createSignal<Alert[]>([]);
/** Programs whose unusual uploads are not told. */
export const [muted, setMuted] = createSignal<string[]>([]);
/** The dialog with every alert, opened by the bell. */
export const [alertsOpen, setAlertsOpen] = createSignal(false);

const READ_KEY = "sluice.read";

function stored(): string | null {
  try {
    return window.localStorage.getItem(READ_KEY);
  } catch {
    return null;
  }
}

// `null` until the first list came, on a PC where nothing was saved.
const [seen, setSeen] = createSignal<Read | null>(parseRead(stored()));

function see(next: Read): void {
  setSeen(next);
  try {
    window.localStorage.setItem(READ_KEY, JSON.stringify(next));
  } catch {
    // It then lasts until the window closes.
  }
}

/** The alerts nobody has looked at. Newest first. */
export const news = createRoot(() => createMemo(() => unread(alerts(), seen() ?? NOTHING_READ)));

/** One was dealt with. It stays in the log. */
export const putAway = (alert: Alert) => see(readOne(seen() ?? NOTHING_READ, alert, alerts()));

/** The log was opened, so all of them have been seen. */
export const seeAll = () => see(readAll(seen() ?? NOTHING_READ, alerts()));

async function read(): Promise<void> {
  try {
    const next = await invoke<Alert[]>("alerts_list");
    if (seen() === null) see(startReading(next, Date.now() / 1000));
    setAlerts((prev) => keepRows(prev, next));
    setMuted(await invoke<string[]>("alerts_muted"));
  } catch {
    // The list stays as it was.
  }
}

/** Read the alerts now and as long as the screen lives. Returns the way to stop. */
export function watchAlerts(): () => void {
  void read();
  const timer = setInterval(() => void read(), EVERY_MS);
  return () => clearInterval(timer);
}

async function change(command: string, args: Record<string, unknown>): Promise<void> {
  try {
    await invoke(command, args);
  } catch {
    showToast("Could not change the alerts.", "error");
  }
  await read();
}

export const ignoreAlert = (id: number) => change("alert_ignore", { id });

export const clearAlerts = () => change("alerts_clear", { shown: alerts()[0]?.id ?? 0 });

export const muteApp = (app: string) => change("alert_mute", { app });

export const unmuteProgram = (program: string) => change("alert_unmute", { program });
