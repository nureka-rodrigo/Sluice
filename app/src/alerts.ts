// The words of an alert. No Tauri here, so tests can load it.
import { formatBytes, formatClock } from "./format.ts";
import type { Alert } from "./types";

const TITLES: Record<Alert["kind"], string> = {
  new_app: "New app online",
  unusual_upload: "Unusual upload",
  dns_changed: "DNS server changed",
  proxy_changed: "Proxy changed",
  hosts_changed: "Hosts file changed",
  new_device: "New device on your network",
};

export function alertTitle(a: Alert): string {
  return TITLES[a.kind];
}

/** `held` when Sluice blocked the program for being new. */
export function alertText(a: Alert, held = false): string {
  if (a.kind === "new_app" && held) return `${a.name} was new, so Sluice blocked it.`;
  // A count instead of a name when many came at once.
  if (a.kind === "dns_changed") {
    return a.bytes ? `${a.bytes} new DNS servers were set.` : `A new DNS server was set: ${a.name}.`;
  }
  // A proxy is one user's, and every user reads the alerts, so its value is not sent.
  if (a.kind === "proxy_changed") return "A user's proxy settings changed. Check them in Windows Settings.";
  if (a.kind === "hosts_changed") {
    if (a.bytes) return `${a.bytes} lines were added to the hosts file.`;
    return a.name ? `A line was added to the hosts file: ${a.name}.` : "The hosts file changed.";
  }
  if (a.kind === "new_device") {
    return a.bytes ? `${a.bytes} devices not seen here before.` : `Sluice has not seen this device here before: ${a.name}.`;
  }
  return a.kind === "new_app"
    ? `${a.name} used the internet for the first time.`
    : `${a.name} uploaded ${formatBytes(a.bytes)} in 10 minutes.`;
}

/** "14:05" today, "Dec 5, 14:05" before. */
export function alertWhen(atS: number, now = new Date()): string {
  const at = new Date(atS * 1000);
  const clock = formatClock(at.getTime());
  if (at.toDateString() === now.toDateString()) return clock;
  return `${at.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${clock}`;
}

/** `next`, with each alert already on screen kept as the same object, so its
 * row is not rebuilt under the pointer or the focus. */
export function keepRows(prev: Alert[], next: Alert[]): Alert[] {
  const old = new Map(prev.map((a) => [a.id, a]));
  const rows = next.map((a) => {
    const was = old.get(a.id);
    return was && was.at === a.at && was.app === a.app ? was : a;
  });
  return rows.length === prev.length && rows.every((a, i) => a === prev[i]) ? prev : rows;
}

/** The file name of a silenced program, which is a path with its version folders starred. */
export function mutedName(program: string): string {
  return program.slice(program.lastIndexOf("\\") + 1);
}
