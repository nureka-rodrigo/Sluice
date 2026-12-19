// What the service banner says and offers. No Solid or Tauri imports, so
// Node's type stripping can run the tests without a bundler.
import type { DaemonStatus, Elevated, ServiceState } from "./types";

/** What a button can ask for: install the service, or start the installed one. */
export type Action = "setup" | "start";

export interface Banner {
  text: string;
  /** The one button, if any. `busy` means its run is in progress, so it is disabled. */
  action: { kind: Action; label: string; busy: boolean } | null;
}

export interface BannerInput {
  status: DaemonStatus | null;
  service: ServiceState | null;
  /** The action whose run (UAC prompt included) is in progress. */
  busy: Action | null;
  /** How the last run ended, kept until the service state changes. */
  last: { action: Action; result: Elevated } | null;
}

const LABELS: Record<Action, [idle: string, busy: string]> = {
  setup: ["Set up", "Setting up"],
  start: ["Start", "Starting"],
};

const NAMES: Record<Action, string> = { setup: "Setup", start: "Start" };

function offer(kind: Action, busy: Action | null): Banner["action"] {
  const isBusy = busy === kind;
  return { kind, label: LABELS[kind][isBusy ? 1 : 0], busy: isBusy };
}

/** The banner for the daemon and service state, or `null` when there is nothing to say. */
export function bannerFor(i: BannerInput): Banner | null {
  const { status } = i;
  if (status === null || status.state === "connected") return null;
  if (status.state === "version_mismatch") {
    return {
      text: `Sluice service ${status.daemon_version} (protocol ${status.daemon_protocol}) does not match this app ${status.client_version} (protocol ${status.client_protocol}). Run the same build of both.`,
      action: null,
    };
  }
  switch (i.service) {
    case "not_installed":
      return withLast(
        i,
        "setup",
        "Sluice needs its background service to see per-app traffic. Windows will ask for administrator rights once to install it.",
      );
    case "stopped":
      return withLast(i, "start", "The Sluice service is installed but stopped.");
    case "starting":
      return { text: "The Sluice service is starting.", action: null };
    case "stopping":
      return { text: "The Sluice service is stopping.", action: null };
    case "running":
      return { text: "Connecting to the Sluice service.", action: null };
    default:
      return { text: "Sluice service is not running (start sluiced as administrator)", action: null };
  }
}

/** The banner for an offered action, with how that action's last run ended in place of the usual text. */
function withLast(i: BannerInput, kind: Action, text: string): Banner {
  const last = i.last?.action === kind ? i.last.result : null;
  const name = NAMES[kind];
  if (last?.result === "no_daemon_exe") {
    // Set up looks for sluiced.exe next to the app: nothing to press if it is not there.
    if (kind === "setup") return { text: "Sluice cannot find sluiced.exe next to the app.", action: null };
    // Start runs the installed copy. When that is gone, Set up puts a new one in place.
    return { text: "The installed copy of Sluice is missing. Set up will put it back.", action: offer("setup", i.busy) };
  }
  if (last?.result === "cancelled") {
    return { text: `${name} was cancelled. Sluice cannot show live traffic without it.`, action: offer(kind, i.busy) };
  }
  if (last?.result === "failed") {
    return {
      text: `${name} failed (code ${last.code}). Run sluiced ${kind} from an administrator terminal to see why.`,
      action: offer(kind, i.busy),
    };
  }
  return { text, action: offer(kind, i.busy) };
}
