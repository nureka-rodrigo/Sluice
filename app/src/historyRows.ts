// The rows beside History's picture: apps, hosts, countries or types of traffic, and what they ask the service for.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { countryName, type Countries } from "./lists.ts";
import { placesPast } from "./map/places.ts";
import { plainName } from "./names.ts";
import type { Claim } from "./picture/lanes.ts";
import { appItems, filterOf, hostItems, hostsFor, kindItems, markListed, MAX_CHIPS_PER_LIST, total, type Chip, type ChipDim, type HostsIn, type UsageItem } from "./trafficData.ts";
import type { TrafficFilter, TrafficReply } from "./types";

export type List = "apps" | "hosts" | "countries" | "types";

/** What the service calls the host of bytes that no connection accounted for. */
const NO_HOST = "(not attributed)";

/** What a row of each list filters on. */
export const DIM: Record<List, Exclude<ChipDim, "scope">> = { apps: "app", hosts: "host", countries: "country", types: "kind" };

/** Each country that something moved to or from, the busiest first, and what cannot be placed. */
function countryItems(reply: Pick<TrafficReply, "hosts">, countries: Countries): UsageItem[] {
  const { by, unknown } = placesPast(reply.hosts, countries);
  const item = (key: string, name: string, m: { count: number; down: number; up: number }): UsageItem => ({
    key,
    name,
    sub: `${m.count} ${m.count === 1 ? "host" : "hosts"}`,
    iconApp: null,
    up: m.up,
    down: m.down,
  });
  const known = [...by].map(([code, m]) => item(code, countryName(code), m)).sort((a, b) => total(b) - total(a));
  return [...known, { ...item("", "Not known where", unknown), sub: "" }];
}

/** Everything in a list that moved something. `listed` says which hosts are on a list of the user's. */
export function rowsOf(reply: Pick<TrafficReply, "apps" | "hosts" | "kinds">, list: List, listed: (host: string) => boolean = () => false, countries: Countries | null = null): UsageItem[] {
  const some = (items: UsageItem[]) => items.filter((i) => total(i) > 0);
  if (list === "types") return some(kindItems(reply));
  if (list === "countries") return countries === null ? [] : some(countryItems(reply, countries));
  // The row for all the small apps has an icon like any other, a letter.
  if (list === "apps") return some(appItems(reply)).map((i) => ({ ...i, name: plainName(i.key, i.name), iconApp: i.key }));
  const hosts = some(hostItems(reply)).map((i) => ({
    ...i,
    name: i.key === NO_HOST ? "Host not known" : i.name,
    sub: i.iconApp === null ? "" : plainName(i.iconApp, i.sub),
  }));
  return markListed(hosts, listed);
}

/** The filter for the picture: what was picked out, and in the list on show what Find found, if anything was typed. */
export function askedFor(chips: Chip[], list: List, found: string[] | null, hostsIn?: HostsIn): TrafficFilter {
  const filter = filterOf(chips, hostsIn);
  if (found === null || found.length === 0) return filter;
  if (list === "countries") return { ...filter, hosts: hostsFor(found, [], hostsIn ?? (() => [])) };
  return { ...filter, [list === "types" ? "kinds" : list]: found.slice(0, MAX_CHIPS_PER_LIST) };
}

/** The rows as they ask for a place on the stage. Those picked out have one even without any traffic. */
export function claimsOf(rows: UsageItem[], chips: Chip[], list: List): Claim[] {
  const own = chips.filter((c) => c.dim === DIM[list]);
  const must = new Set(own.map((c) => c.key));
  const there = new Set(rows.map((r) => r.key));
  const claim = (app: string, name: string, weight: number): Claim => ({ app, name, weight, shut: false, must: must.has(app) });
  return [...rows.map((r) => claim(r.key, r.name, total(r))), ...own.filter((c) => !there.has(c.key)).map((c) => claim(c.key, c.label, 0))];
}

const NAMES: Record<List, { one: string; many: string }> = {
  apps: { one: "app", many: "apps" },
  hosts: { one: "host", many: "hosts" },
  countries: { one: "country", many: "countries" },
  types: { one: "type of traffic", many: "types of traffic" },
};

/** The line above the rows. `typed` is whether Find narrows them. */
export function countText(n: number, list: List, typed: boolean): string {
  const { one, many } = NAMES[list];
  if (typed) return n === 0 ? `No ${one} matches` : `${n} found`;
  return n === 0 ? "" : `${n} ${n === 1 ? one : many}`;
}
