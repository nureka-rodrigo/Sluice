// What the Settings screen says and offers. No Solid or Tauri imports, so
// Node's type stripping can run the tests without a bundler.
import { PLATFORM } from "./platform.ts";
import type { Elevated, ElevatedAction, ServiceState } from "./types";

/** A button on the Service card. Repair and Set up both run `sluiced setup`. */
export type ServiceAction = "setup" | "start" | "stop" | "repair" | "uninstall";

/** How far back History goes, and how finely. Mirrors the `traffic_*` tables in sluice-store (`traffic.rs`). */
export const RETENTION_TEXT = "Sluice keeps the last day by the minute, the last 31 days by the hour and the last 2 years by the day.";

/** Under the sign-in switch: what signing in does with the tray switch as it is. */
export function startupNote(keepInTray: boolean): string {
  return keepInTray ? "Sluice starts next to the clock, with no window." : "The window opens when you sign in.";
}

/** Under the tray switch. */
export const TRAY_HELPER = "Sluice stays next to the clock when you close the window. Turn this off and closing quits.";

/** What uninstalling the service means. */
export function uninstallText(limited: boolean): string {
  return `Nothing is measured until you set it up again${limited ? ", and all your limits are lifted" : ""}.`;
}

/**
 * The service state in words, and the buttons that fit it. Pending and unknown states offer none, and
 * where a package brings the service there is nothing to install, repair or remove here.
 */
export function serviceCard(state: ServiceState | null, os = PLATFORM): { label: string; actions: ServiceAction[] } {
  const card = cardOf(state);
  return os.packaged ? { ...card, actions: card.actions.filter((a) => a === "start" || a === "stop") } : card;
}

function cardOf(state: ServiceState | null): { label: string; actions: ServiceAction[] } {
  switch (state) {
    case "not_installed":
      return { label: "Not installed", actions: ["setup"] };
    case "stopped":
      return { label: "Stopped", actions: ["start", "repair", "uninstall"] };
    case "running":
      return { label: "Running", actions: ["stop", "repair", "uninstall"] };
    case "starting":
      return { label: "Starting", actions: [] };
    case "stopping":
      return { label: "Stopping", actions: [] };
    default:
      return { label: "Unknown", actions: [] };
  }
}

/**
 * Whether a polled service state should wipe the last run's message. A run
 * often changes the state itself (Repair stops the service and then fails, a
 * purge removes it and then fails), so the message stays until the run has
 * settled, and only a later change clears it.
 */
export function clearsResult(settling: boolean, prev: ServiceState | null, next: ServiceState): boolean {
  return !settling && prev !== next;
}

/** The command a button runs. Only an Uninstall with the box ticked deletes history. */
export function elevatedAction(action: ServiceAction, deleteHistory: boolean): ElevatedAction {
  switch (action) {
    case "setup":
    case "repair":
      return "setup";
    case "uninstall":
      return deleteHistory ? "uninstall_purge" : "uninstall";
    default:
      return action;
  }
}

const LABELS: Record<ServiceAction, string> = {
  setup: "Set up",
  start: "Start",
  stop: "Stop",
  repair: "Repair",
  uninstall: "Uninstall",
};

export function actionLabel(action: ServiceAction): string {
  return LABELS[action];
}

/** What to tell the user after a run, or `null` when it worked. */
export function resultText(action: ServiceAction, result: Elevated, os = PLATFORM): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return `${LABELS[action]} was cancelled.`;
    case "failed": {
      const word = elevatedAction(action, false);
      return `${LABELS[action]} failed (code ${result.code}). ${os.byHand(word)}`;
    }
    case "no_daemon_exe":
      return os.noDaemon;
  }
}
