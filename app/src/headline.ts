// The sentence at the top of Now. It speaks of shares of the traffic there is: Sluice does not know
// the speed of the line. No Solid, DOM or Tauri imports, so Node can run the tests.
import { plainName } from "./names.ts";
import type { ServiceState } from "./types";

export interface Part {
  app: string;
  name: string;
  /** What it moved in the last seconds. */
  bytes: number;
}

/** `quiet` is how many bytes in all still count as nothing. */
export function headline(parts: Part[], quiet = 0): string {
  const all = parts.reduce((n, p) => n + p.bytes, 0);
  if (all <= quiet) return "The network is quiet";
  const [first, second] = [...parts].sort((a, b) => b.bytes - a.bytes);
  const name = (p: Part) => plainName(p.app, p.name);
  const count = parts.filter((p) => p.bytes > 0).length;
  if (count === 1) return `Only ${name(first)} is using the network`;
  if (first.bytes >= 0.6 * all) return `Most of your traffic is ${name(first)}`;
  if (first.bytes + second.bytes >= 0.7 * all) return `${name(first)} and ${name(second)} make up most of your traffic`;
  return `Your traffic is spread over ${count} apps`;
}

/** The sentence while the service does not answer. What can be done about it is said below it. */
export function resting(service: ServiceState | null): string {
  switch (service) {
    case "not_installed":
      return "Set up Sluice to see your traffic";
    case "stopped":
      return "Sluice is stopped";
    case "starting":
      return "Sluice is starting";
    default:
      return "No traffic to show";
  }
}

/** A sentence stays at least this long. */
export const HOLD_MS = 5000;

export interface Held {
  text: string;
  since: number;
}

/** The sentence to show, given the one on show and the one that would fit now. */
export function hold(shown: Held | null, text: string, nowMs: number): Held {
  if (shown !== null && (shown.text === text || nowMs - shown.since < HOLD_MS)) return shown;
  return { text, since: nowMs };
}
