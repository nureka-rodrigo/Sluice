// What the app keeps on its own side, so that the tray goes by it with no window open.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import type { Plan, Prefs } from "./types";

type Kind = "tray" | "plan" | "notify";
/** What Windows may show. */
export type Notify = "notify_new_app" | "notify_upload" | "notify_system" | "notify_device" | "notify_weekly";

/** `null` until they are read. */
export const [prefs, setPrefs] = createSignal<Prefs | null>(null);
const [trouble, setTrouble] = createSignal<{ of: Kind | null; text: string } | null>(null);

/** What went wrong with the last change of this kind, or with reading them all. */
export const prefsTrouble = (of: Kind): string | null => {
  const t = trouble();
  return t !== null && (t.of === null || t.of === of) ? t.text : null;
};

export async function readPrefs(): Promise<void> {
  try {
    setPrefs(await invoke<Prefs>("prefs_get"));
  } catch {
    if (prefs() === null) setTrouble({ of: null, text: "Could not read this setting." });
  }
}

// Only the newest change may put things back.
let latest = 0;

/** Shows the change at once, and what is really kept if it did not work. Whether it did. */
async function change(of: Kind, to: (now: Prefs) => Partial<Prefs>, command: string, args: (next: Prefs) => Record<string, unknown>): Promise<boolean> {
  const now = prefs();
  if (now === null) return false;
  const mine = ++latest;
  const next = { ...now, ...to(now) };
  setPrefs(next);
  setTrouble(null);
  try {
    await invoke(command, args(next));
    return true;
  } catch (e) {
    if (mine === latest) {
      setTrouble({ of, text: typeof e === "string" && e ? e : "Could not change the setting." });
      await readPrefs();
    }
    return false;
  }
}

export const keepInTray = (on: boolean) => change("tray", () => ({ keep_in_tray: on }), "prefs_set_keep_in_tray", () => ({ on }));

export const savePlan = (to: Partial<Plan>) =>
  change("plan", (now) => ({ plan: { ...now.plan, ...to } }), "prefs_set_plan", (next) => ({ plan: next.plan }));

export const saveNotify = (to: Partial<Record<Notify, boolean>>) =>
  change("notify", () => to, "prefs_set_notify", (next) => ({
    newApp: next.notify_new_app,
    upload: next.notify_upload,
    system: next.notify_system,
    device: next.notify_device,
    weekly: next.notify_weekly,
  }));
