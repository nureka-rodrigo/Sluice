// Pure helpers for lists of what moved, and for filters. No Solid or Tauri imports, so Node can run the tests.
import { busiestHosts } from "./map/places.ts";
import type { ByteTotals, ScopeTotals, TrafficFilter, TrafficReply } from "./types";

/** One row of a usage list: an app, a host or a traffic type. */
export interface UsageItem {
  /** What a filter would name: the app id, the host, the traffic type. */
  key: string;
  name: string;
  /** A second line: the app behind a host. Empty when there is none. */
  sub: string;
  /** The second line is a warning. */
  warn?: boolean;
  /** The app whose icon to show, or null for none. */
  iconApp: string | null;
  up: number;
  down: number;
}

export function appItems(reply: Pick<TrafficReply, "apps">): UsageItem[] {
  return reply.apps.map((a) => ({
    key: a.app,
    name: a.name,
    sub: "",
    // The "Other" row has no executable.
    iconApp: a.app === "" ? null : a.app,
    up: a.up,
    down: a.down,
  }));
}

export function hostItems(reply: Pick<TrafficReply, "hosts">): UsageItem[] {
  return reply.hosts.map((h) => ({
    key: h.host,
    name: h.host,
    sub: h.top_app_name,
    iconApp: h.top_app === "" ? null : h.top_app,
    up: h.up,
    down: h.down,
  }));
}

export function kindItems(reply: Pick<TrafficReply, "kinds">): UsageItem[] {
  return reply.kinds.map((k) => ({ key: k.kind, name: k.kind, sub: "", iconApp: null, up: k.up, down: k.down }));
}

/** Rows whose name, second line or key contains `query` (case-insensitive). An empty query keeps every row. */
export function matching(items: UsageItem[], query: string): UsageItem[] {
  const q = query.trim().toLowerCase();
  if (q === "") return items;
  return items.filter(
    (i) => i.name.toLowerCase().includes(q) || i.sub.toLowerCase().includes(q) || i.key.toLowerCase().includes(q),
  );
}

export const total = (t: ByteTotals): number => t.up + t.down;

/** The largest row's bytes, so bars can be scaled to it. */
export function largest(items: UsageItem[]): number {
  return items.reduce((n, i) => Math.max(n, i.up + i.down), 0);
}

/** A row's bar length, as a percentage of the largest row. A row with bytes always shows a sliver. */
export function barPct(item: ByteTotals, max: number): number {
  const bytes = total(item);
  if (bytes <= 0 || max <= 0) return 0;
  return Math.max(1, Math.min(100, (bytes / max) * 100));
}

/** The part of a row's bytes that is download, as a percentage. */
export function downPct(item: ByteTotals): number {
  const bytes = total(item);
  return bytes > 0 ? (item.down / bytes) * 100 : 0;
}

/** A row's share of the whole window, as a percentage. */
export function sharePct(item: ByteTotals, grand: number): number {
  return grand > 0 ? (total(item) / grand) * 100 : 0;
}

/** The internet and local-network bars, scaled to the larger of the two. */
export function scopeBars(scopes: ScopeTotals): { internet: ByteTotals; local: ByteTotals; max: number } {
  return {
    internet: scopes.internet,
    local: scopes.local,
    max: Math.max(total(scopes.internet), total(scopes.local)),
  };
}

/** What a chip filters on. */
export type ChipDim = "app" | "host" | "country" | "kind" | "scope";

/** One active filter: a row the user picked, kept with its name so the chip can say it. */
export interface Chip {
  dim: ChipDim;
  /** The app id, host, code of a country, traffic type, or "internet" / "local". */
  key: string;
  label: string;
}

/** The most entries one list may filter on; the service refuses more. */
export const MAX_CHIPS_PER_LIST = 32;

const sameChip = (a: Chip, b: Chip) => a.dim === b.dim && a.key === b.key;

/**
 * The chips after the user clicks `chip`: one already there is removed, a new
 * one is added (a scope replaces the other scope, as the two are exclusive).
 * Past the service's cap for a list, a new chip is ignored.
 */
export function toggleChip(chips: Chip[], chip: Chip): Chip[] {
  if (chips.some((c) => sameChip(c, chip))) return chips.filter((c) => !sameChip(c, chip));
  if (chip.dim === "scope") return [...chips.filter((c) => c.dim !== "scope"), chip];
  if (chips.filter((c) => c.dim === chip.dim).length >= MAX_CHIPS_PER_LIST) return chips;
  return [...chips, chip];
}

/** Which hosts are in a country, the busiest first. */
export type HostsIn = (country: string) => string[];

/**
 * The service knows hosts and no countries, so a country is asked for by its hosts. In the order of their names, as
 * the same ones in another order would be another request.
 */
export function hostsFor(countries: string[], hosts: string[], hostsIn: HostsIn): string[] {
  if (countries.length === 0) return hosts;
  const all = busiestHosts([...new Set([...hosts, ...countries.flatMap(hostsIn)])]);
  // No hosts would ask for all of them. No host has this name.
  return all.length === 0 ? [""] : all.sort();
}

/** The request filter for a set of chips. */
export function filterOf(chips: Chip[], hostsIn: HostsIn = () => []): TrafficFilter {
  const keys = (dim: ChipDim) => chips.filter((c) => c.dim === dim).map((c) => c.key);
  const scope = keys("scope")[0];
  return {
    apps: keys("app"),
    hosts: hostsFor(keys("country"), keys("host"), hostsIn),
    kinds: keys("kind"),
    scope: scope === "internet" || scope === "local" ? scope : null,
  };
}

/** The keys of one list's chips, for marking its selected rows. */
export function selectedKeys(chips: Chip[], dim: ChipDim): Set<string> {
  return new Set(chips.filter((c) => c.dim === dim).map((c) => c.key));
}

/** `items`, with those `listed` names saying so on their second line. */
export function markListed(items: UsageItem[], listed: (key: string) => boolean): UsageItem[] {
  return items.map((i) =>
    listed(i.key) ? { ...i, sub: i.sub ? `On your list, ${i.sub}` : "On your list", warn: true } : i,
  );
}
