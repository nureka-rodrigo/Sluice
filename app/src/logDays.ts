// The log: alerts under the days they came on. No Solid, DOM or Tauri imports, so Node can run the tests.
import { alertText, alertTitle } from "./alerts.ts";
import { plainName } from "./names.ts";
import type { Alert } from "./types";

export interface LogDay {
  /** Tells it from the other days. */
  key: string;
  title: string;
  alerts: Alert[];
}

function dayTitle(day: Date, now: Date): string {
  if (day.toDateString() === now.toDateString()) return "Today";
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (day.toDateString() === yesterday.toDateString()) return "Yesterday";
  return day.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });
}

/** `alerts`, which come newest first, by day. */
export function byDay(alerts: Alert[], now: Date): LogDay[] {
  const days: LogDay[] = [];
  for (const a of alerts) {
    const day = new Date(a.at * 1000);
    const key = day.toDateString();
    if (days[days.length - 1]?.key !== key) days.push({ key, title: dayTitle(day, now), alerts: [] });
    days[days.length - 1].alerts.push(a);
  }
  return days;
}

/** What an alert says, with the name of its app apart, which can be clicked. */
export function wordsOf(a: Alert, held: boolean): { name: string | null; rest: string } {
  if (a.kind !== "new_app" && a.kind !== "unusual_upload") return { name: null, rest: alertText(a) };
  const name = plainName(a.app, a.name);
  // Every text about an app begins with its name.
  return { name, rest: alertText({ ...a, name }, held).slice(name.length) };
}

export type LogKind = "all" | "apps" | "uploads" | "network" | "devices";

export const LOG_KINDS: { value: LogKind; label: string }[] = [
  { value: "all", label: "Everything" },
  { value: "apps", label: "New apps" },
  { value: "uploads", label: "Unusual uploads" },
  { value: "network", label: "Network settings" },
  { value: "devices", label: "New devices" },
];

const KIND_OF: Record<Alert["kind"], LogKind> = {
  new_app: "apps",
  unusual_upload: "uploads",
  dns_changed: "network",
  proxy_changed: "network",
  hosts_changed: "network",
  new_device: "devices",
};

/** The alerts of one kind that have `query` in their words or in the path of their app. */
export function pickAlerts(alerts: Alert[], kind: LogKind, query: string): Alert[] {
  const q = query.trim().toLowerCase();
  return alerts.filter((a) => {
    if (kind !== "all" && KIND_OF[a.kind] !== kind) return false;
    if (q === "") return true;
    const { name, rest } = wordsOf(a, false);
    return [alertTitle(a), `${name ?? ""}${rest}`, a.app].some((text) => text.toLowerCase().includes(q));
  });
}

/** How many there are of each kind, under what is typed. */
export function kindCounts(alerts: Alert[], query: string): Record<LogKind, number> {
  const counts: Record<LogKind, number> = { all: 0, apps: 0, uploads: 0, network: 0, devices: 0 };
  for (const a of pickAlerts(alerts, "all", query)) {
    counts.all += 1;
    counts[KIND_OF[a.kind]] += 1;
  }
  return counts;
}

/** "9 alerts, 3 new". */
export function logTitle(all: number, fresh: number): string {
  if (all === 0) return "No alerts";
  const alerts = all === 1 ? "alert" : "alerts";
  if (fresh === all) return `${all} new ${alerts}`;
  return fresh > 0 ? `${all} ${alerts}, ${fresh} new` : `${all} ${alerts}`;
}
