// Pure helpers for the Connections screen. No Solid or Tauri imports,
// so Node's type stripping can run the tests without a bundler.
import { countryName, countryOf, type Countries } from "./lists.ts";
import { plainName } from "./names.ts";
import type { ConnState, Connection, Rate } from "./types";

export type SortKey = "app" | "host" | "port" | "proto" | "state" | "down" | "up" | "open";

type Place = "all" | "internet" | "local" | "listening";
/** Where a connection leads: one of these, or `in:` and a country. One that is listening has nobody at its other end yet. */
export type Where = Place | `in:${string}`;

const IN = "in:";
export const inCountry = (code: string): Where => `${IN}${code}`;
/** The country that is picked, or `null` when it is not one. */
export const countryIn = (where: Where): string | null => (where.startsWith(IN) ? where.slice(IN.length) : null);
export type Proto = "all" | "tcp" | "udp";

export interface Filter {
  text: string;
  where: Where;
  proto: Proto;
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

/** Seconds that a speed in the table is the average of. */
const SECONDS = 3;

export interface Calm {
  rows: Connection[];
  /** The last speeds of each row, by its id. */
  recent: ReadonlyMap<string, Rate[]>;
}

/**
 * The rows of the newest second with the speeds of the last few. Traffic comes in bursts, and a list
 * ordered by the speed of one second would jump about with them.
 */
export function calmRates(was: Calm | null, now: Connection[]): Calm {
  const recent = new Map<string, Rate[]>();
  const rows = keyConnections(now).map(({ id, row }) => {
    const last = [...(was?.recent.get(id) ?? []), row.rate].slice(-SECONDS);
    recent.set(id, last);
    if (row.state === "closed") return row;
    const mean = (pick: (r: Rate) => number) => Math.round(last.reduce((n, r) => n + pick(r), 0) / last.length);
    return { ...row, rate: { up_bps: mean((r) => r.up_bps), down_bps: mean((r) => r.down_bps) } };
  });
  return { rows, recent };
}

const whereOf = (c: Connection): Exclude<Place, "all"> => (c.remote_ip === null ? "listening" : (c.scope ?? "internet"));

/** The rows with the country of each address on the internet that the list knows. */
export function withCountry(rows: Connection[], countries: Countries | null): Connection[] {
  if (countries === null) return rows;
  return rows.map((c) => {
    const country = c.scope === "internet" && c.remote_ip !== null ? countryOf(countries, c.remote_ip) : null;
    return country === null ? c : { ...c, country };
  });
}

const leadsTo = (c: Connection, where: Where): boolean => {
  const country = countryIn(where);
  return country === null ? where === "all" || whereOf(c) === where : c.country === country;
};

/**
 * Rows matching the text (app name, as it is and as Sluice says it, or path, host, address or country, ignoring case and surrounding
 * spaces) and the filters. Returns `rows` itself when nothing is filtered.
 */
export function filterConnections(rows: Connection[], q: Filter): Connection[] {
  const text = q.text.trim().toLowerCase();
  if (text === "" && q.where === "all" && q.proto === "all") return rows;
  return rows.filter((c) => {
    if (q.proto !== "all" && c.transport !== q.proto) return false;
    if (!leadsTo(c, q.where)) return false;
    if (text === "") return true;
    return [c.name, plainName(c.app, c.name), c.app, c.host, c.remote_ip, c.country, c.country && countryName(c.country), ...(c.services ?? [])].some(
      (s) => !!s && s.toLowerCase().includes(text),
    );
  });
}

/** How many each place has, and the country that is picked, with the other filters as they are. Those that have closed do not count any more. */
export function whereCounts(rows: Connection[], q: Filter): Record<string, number> {
  const counts: Record<string, number> = { all: 0, internet: 0, local: 0, listening: 0 };
  const picked = countryIn(q.where) !== null;
  if (picked) counts[q.where] = 0;
  for (const c of filterConnections(rows, { ...q, where: "all" })) {
    if (c.state === "closed") continue;
    counts.all += 1;
    counts[whereOf(c)] += 1;
    if (picked && leadsTo(c, q.where)) counts[q.where] += 1;
  }
  return counts;
}

/** Counted as the service counts them: without those that listen and those that have closed. */
export function connectionsTitle(rows: Connection[]): string {
  const open = rows.filter((c) => c.remote_ip !== null && c.state !== "closed" && c.state !== "listening");
  if (open.length === 0) return "No open connections";
  if (open.length === 1) return "1 open connection";
  const apps = new Set(open.map((c) => c.app)).size;
  return `${open.length.toLocaleString("en-US")} open connections from ${apps} ${apps === 1 ? "app" : "apps"}`;
}

/** What stands under a host: its address, when that is not its name already, and where in the world it is. */
export function placeText(c: Connection): string {
  const where = c.scope === "local" ? "on the local network" : c.country ? countryName(c.country) : "";
  const text = [c.host !== null ? c.remote_ip : null, where].filter(Boolean).join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** What runs programs that other people wrote: on Linux, many services are written in one of these. */
const RUNS_OTHERS = /^\/.*\/((python|perl|ruby|php)[\d.]*|node|java|dotnet|mono(-sgen)?)$/;

/** Whether a row is one of the many processes of a program that runs services. */
export function isServiceHost(c: Connection): boolean {
  return c.app.toLowerCase().endsWith("\\svchost.exe") || RUNS_OTHERS.test(c.app);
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

/** A row of such a process under the name of the services it runs, where they are known. */
export function nameServices(rows: Connection[], services: ReadonlyMap<number, string[]>): Connection[] {
  return rows.map((c) => {
    const names = isServiceHost(c) ? services.get(c.pid) : undefined;
    return names?.length ? { ...c, name: serviceLabel(names), services: names } : c;
  });
}

/** What a program is called beside its connections. */
export function shownName(c: { app: string; name: string; services?: string[] }): string {
  return c.services?.length ? c.name : plainName(c.app, c.name);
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

/** Why there are no rows. `some` is whether there would be any without what was typed and picked. */
export function nothingText(query: string, some: boolean): string {
  const q = query.trim();
  if (q !== "") return `No connection matches \u201c${q}\u201d.`;
  return some ? "No connection matches the filters." : "No program has a connection open.";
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
