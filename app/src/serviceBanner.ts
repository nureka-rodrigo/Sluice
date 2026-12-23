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

interface Words {
  kind: Action;
  label: string;
  /** While it runs. */
  busy: string;
  /** It, as the beginning of a sentence. */
  name: string;
}

const SETUP: Words = { kind: "setup", label: "Set up", busy: "Setting up", name: "Setup" };
const START: Words = { kind: "start", label: "Start", busy: "Starting", name: "Start" };
/** Setting it up again puts the service that came with this app in place of the old one. */
const UPDATE: Words = { kind: "setup", label: "Update the service", busy: "Updating", name: "The update" };

function offer(words: Words, busy: Action | null): Banner["action"] {
  const isBusy = busy === words.kind;
  return { kind: words.kind, label: isBusy ? words.busy : words.label, busy: isBusy };
}

/** The banner for the daemon and service state, or `null` when there is nothing to say. */
export function bannerFor(i: BannerInput): Banner | null {
  const { status } = i;
  if (status === null || status.state === "connected") return null;
  if (status.state === "version_mismatch") {
    if (status.daemon_protocol < status.client_protocol) {
      return withLast(i, UPDATE, "The service is older than this version of Sluice. Update it to see your traffic.");
    }
    return { text: "This window is older than the service. Quit Sluice and open it again, or install the newest version.", action: null };
  }
  switch (i.service) {
    case "not_installed":
      return withLast(
        i,
        SETUP,
        "Sluice counts what each app sends and receives with a small service in the background. Windows asks for administrator rights once, to install it.",
      );
    case "stopped":
      return withLast(i, START, "Nothing is measured while the service is stopped.");
    case "starting":
      return { text: "The service is starting.", action: null };
    case "stopping":
      return { text: "The service is stopping.", action: null };
    case "running":
      return { text: "Connecting to the service.", action: null };
    default:
      return { text: "Sluice cannot reach its service.", action: null };
  }
}

/** The banner for an offered action, with how that action's last run ended in place of the usual text. */
function withLast(i: BannerInput, words: Words, text: string): Banner {
  const { kind, name } = words;
  const last = i.last?.action === kind ? i.last.result : null;
  if (last?.result === "no_daemon_exe") {
    // Set up looks for sluiced.exe next to the app: nothing to press if it is not there.
    if (kind === "setup") return { text: "Sluice cannot find sluiced.exe next to the app.", action: null };
    // Start runs the installed copy. When that is gone, Set up puts a new one in place.
    return { text: "The installed copy of Sluice is missing. Set up will put it back.", action: offer(SETUP, i.busy) };
  }
  if (last?.result === "cancelled") {
    return { text: `${name} was cancelled. Sluice cannot show live traffic without it.`, action: offer(words, i.busy) };
  }
  if (last?.result === "failed") {
    return {
      text: `${name} failed (code ${last.code}). Run sluiced ${kind} from an administrator terminal to see why.`,
      action: offer(words, i.busy),
    };
  }
  return { text, action: offer(words, i.busy) };
}
