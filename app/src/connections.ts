// Pure helpers for the Connections screen. No Solid, Tauri or uPlot imports,
// so Node's type stripping can run the tests without a bundler.
import { countryName } from "./lists.ts";
import type { ConnState, Connection } from "./types";

export type SortKey = "app" | "host" | "port" | "proto" | "state" | "down" | "up" | "open";

export interface Filter {
  text: string;
  tcp: boolean;
  udp: boolean;
  internet: boolean;
  local: boolean;
}

export interface AppGroup {
  /** What tells this group from the others: the app, and its service if it has one. */
  key: string;
  app: string;
  name: string;
  services?: string[];
  count: number;
  /** Summed rates, bytes per second. */
  down: number;
  up: number;
  rows: Connection[];
}

const STATE_LABELS: Record<ConnState, string> = {
  established: "Established",
  syn_sent: "SYN sent",
  syn_received: "SYN received",
  fin_wait1: "FIN wait 1",
  fin_wait2: "FIN wait 2",
  close_wait: "Close wait",
  closing: "Closing",
  last_ack: "Last ACK",
  listening: "Listening",
  open: "Open",
  closed: "Closed",
};

export function stateLabel(s: ConnState): string {
  return STATE_LABELS[s];
}

/** The port the table shows: the remote one, or the local one of a listener. */
export function shownPort(c: Connection): number {
  return c.remote_port ?? c.local_port;
}

/** A value to order by; null (a listener has no remote host) always sorts last. */
function sortValue(c: Connection, key: SortKey): string | number | null {
  switch (key) {
    case "app":
      return c.name.toLowerCase();
    case "host":
      return (c.host ?? c.remote_ip)?.toLowerCase() ?? null;
    case "port":
      return shownPort(c);
    case "proto":
      return c.transport;
    case "state":
      return stateLabel(c.state);
    case "down":
      return c.rate.down_bps;
    case "up":
      return c.rate.up_bps;
    case "open":
      // Open longest means seen first, so the earliest first_seen is the biggest age.
      return -c.first_seen_ms;
  }
}

function compare(a: string | number, b: string | number): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * `rows` ordered by `key`. Ties go to the busiest download, then upload, then
 * app name, whatever the direction. Does not change `rows`.
 */
export function sortConnections(rows: Connection[], key: SortKey, dir: "asc" | "desc"): Connection[] {
  const sign = dir === "asc" ? 1 : -1;
  return [...rows].sort((a, b) => {
    const x = sortValue(a, key);
    const y = sortValue(b, key);
    if (x === null || y === null) {
      if (x !== y) return x === null ? 1 : -1;
    } else {
      const c = compare(x, y);
      if (c !== 0) return c * sign;
    }
    return (
      b.rate.down_bps - a.rate.down_bps ||
      b.rate.up_bps - a.rate.up_bps ||
      compare(a.name.toLowerCase(), b.name.toLowerCase()) ||
      a.local_port - b.local_port
    );
  });
}

/**
 * Rows matching the text (app name or path, host or IP, ignoring case and
 * surrounding spaces) and the chips. A listener has no scope, so the
 * Internet and Local chips never hide it. Returns `rows` itself when nothing
 * is filtered.
 */
export function filterConnections(rows: Connection[], q: Filter): Connection[] {
  const text = q.text.trim().toLowerCase();
  if (text === "" && q.tcp && q.udp && q.internet && q.local) return rows;
  return rows.filter((c) => {
    if (c.transport === "tcp" ? !q.tcp : !q.udp) return false;
    if (c.scope === "internet" && !q.internet) return false;
    if (c.scope === "local" && !q.local) return false;
    if (text === "") return true;
    return [c.name, c.app, c.host, c.remote_ip, c.country, c.country && countryName(c.country), ...(c.services ?? [])].some(
      (s) => !!s && s.toLowerCase().includes(text),
    );
  });
}

/** Whether a row is one of the many processes that run Windows services. */
export function isServiceHost(c: Connection): boolean {
  return c.app.toLowerCase().endsWith("\\svchost.exe");
}

/** What an app has open now, the busiest first. */
export function openOf(rows: Connection[], app: string): Connection[] {
  const open = rows.filter((c) => c.app === app && c.state !== "closed" && c.state !== "listening");
  return sortConnections(open, "down", "desc").sort((a, b) => busy(b) - busy(a));
}

const busy = (c: Connection) => c.rate.down_bps + c.rate.up_bps;

/** What a process is called by its services: two in full, then a count. */
function serviceLabel(names: string[]): string {
  return names.length > 2 ? `${names[0]} and ${names.length - 1} more` : names.join(", ");
}

/** A `svchost` row under the name of the services its process runs, where they are known. */
export function nameServices(rows: Connection[], services: ReadonlyMap<number, string[]>): Connection[] {
  return rows.map((c) => {
    const names = isServiceHost(c) ? services.get(c.pid) : undefined;
    return names?.length ? { ...c, name: serviceLabel(names), services: names } : c;
  });
}

/** What a name stands for, in full. */
export function nameTip(c: { app: string; services?: string[] }): string {
  return [...(c.services ?? []), c.app].join("\n");
}

/** Rows grouped under their app, in the order each app first appears. */
export function groupByApp(rows: Connection[]): AppGroup[] {
  const groups = new Map<string, AppGroup>();
  for (const c of rows) {
    // By process, not by name: a name arrives late and can change.
    const key = isServiceHost(c) ? `${c.app}|${c.pid}` : c.app;
    let g = groups.get(key);
    if (!g) {
      g = { key, app: c.app, name: c.name, services: c.services, count: 0, down: 0, up: 0, rows: [] };
      groups.set(key, g);
    }
    g.count += 1;
    g.down += c.rate.down_bps;
    g.up += c.rate.up_bps;
    g.rows.push(c);
  }
  return [...groups.values()];
}

/** A copy of `set` with `app` added when it is absent and removed when it is there. */
export function toggleApp(set: ReadonlySet<string>, app: string): Set<string> {
  const next = new Set(set);
  if (!next.delete(app)) next.add(app);
  return next;
}

/** The rows that show under a group: none while its app is collapsed. */
export function visibleRows(group: AppGroup, collapsed: ReadonlySet<string>): Connection[] {
  return collapsed.has(group.key) ? [] : group.rows;
}

/** "12s", "3m", "1h 4m", "2d 3h". */
export function formatAge(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h}h ${m % 60}m`;
  return `${Math.floor(h / 24)}d ${h % 24}h`;
}

/** Identity of a connection from one frame to the next: it does not change as rates and state do. */
export function connectionKey(c: Connection): string {
  return `${c.pid}|${c.transport}|${c.local_port}|${c.remote_ip ?? ""}|${c.remote_port ?? ""}`;
}

/**
 * What the Connections table says when it has no rows. A stopped service
 * comes first: nothing else is true then, whatever is typed in the search.
 */
export function emptyMessage(connected: boolean, query: string, filteredOut: boolean): string {
  if (!connected) return "Connections show here once the Sluice service is running.";
  const q = query.trim();
  if (q !== "") return `No connections match \u201c${q}\u201d`;
  if (filteredOut) return "No connections match these filters.";
  return "No open connections.";
}

/**
 * The ids to show while the order is held for a ping button: those on screen
 * stay where they are, even ones that have gone, and new ones go at the end.
 */
export function holdOrder(shown: string[], next: string[]): string[] {
  const have = new Set(shown);
  return [...shown, ...next.filter((id) => !have.has(id))];
}

/**
 * Pair each row with an id that is unique within the frame. Two rows can
 * share a key (a listener bound on both IPv4 and IPv6 looks the same), so
 * later ones get a `#n` suffix.
 */
export function keyConnections(rows: Connection[]): { id: string; row: Connection }[] {
  const seen = new Map<string, number>();
  return rows.map((row) => {
    const key = connectionKey(row);
    const n = (seen.get(key) ?? 0) + 1;
    seen.set(key, n);
    return { id: n === 1 ? key : `${key}#${n}`, row };
  });
}
