// Traffic by country: how much, how dark its country is, and which numbers have to share a place.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { countryOf, parseIp, type Countries } from "../lists.ts";
import type { Connection, TrafficHost } from "../types";

/** One line of world.json: the code or `null` for land nobody is agreed to own, where its number stands, how wide it is, and its outline. */
export type Outline = [code: string | null, x: number, y: number, size: number, d: string];

/** What went to one country: speeds of so many connections, or bytes of so many hosts. */
export interface Moved {
  count: number;
  down: number;
  up: number;
}

export interface Places {
  by: Map<string, Moved>;
  /** What left the local network, and nobody knows where to. */
  unknown: Moved;
}

const none = (): Moved => ({ count: 0, down: 0, up: 0 });

function add(to: Moved, what: { down: number; up: number }): void {
  to.count += 1;
  to.down += what.down;
  to.up += what.up;
}

function placeIn(places: Places, code: string | null | undefined): Moved {
  if (!code) return places.unknown;
  let place = places.by.get(code);
  if (!place) places.by.set(code, (place = none()));
  return place;
}

/** The open connections by country. Their rows have to have one, see `withCountry`. */
export function placesNow(rows: Connection[]): Places {
  const places: Places = { by: new Map(), unknown: none() };
  for (const c of rows) {
    if (c.scope !== "internet" || c.remote_ip === null || c.state === "closed" || c.state === "listening") continue;
    add(placeIn(places, c.country), { down: c.rate.down_bps, up: c.rate.up_bps });
  }
  return places;
}

/** The hosts of a time by country, and which they are, in the order they came in. */
export function placesPast(hosts: TrafficHost[], countries: Countries): Places & { hostsOf: Map<string, string[]> } {
  const places = { by: new Map<string, Moved>(), unknown: none(), hostsOf: new Map<string, string[]>() };
  for (const h of hosts) {
    if (h.scope === "local" || h.down + h.up <= 0) continue;
    const ip = h.ip ?? (parseIp(h.host) ? h.host : null);
    const code = ip === null ? null : countryOf(countries, ip);
    add(placeIn(places, code), h);
    if (code !== null) places.hostsOf.set(code, [...(places.hostsOf.get(code) ?? []), h.host]);
  }
  return places;
}

/** As many of `hosts`, the busiest first, as one request to the service holds. */
export function busiestHosts(hosts: string[], most = 500, bytes = 40_000): string[] {
  const encoder = new TextEncoder();
  const out: string[] = [];
  let left = bytes;
  for (const h of hosts) {
    const size = encoder.encode(JSON.stringify(h)).length + 1;
    if (out.length === most) break;
    if (size > left) continue;
    left -= size;
    out.push(h);
  }
  return out;
}

/** Where the second, third and fourth shade begin. Each is ten times the one before, and the last is the round amount below `most`. */
export function shadeSteps(most: number): [number, number, number] {
  // The logarithm of a round number can come out a hair below it.
  const top = Math.max(100_000, 10 ** Math.floor(Math.log10(Math.max(1, most)) + 1e-9));
  return [top / 100, top / 10, top];
}

/** 0 for nothing at all, then 1 to 4. */
export function shadeOf(bytes: number, steps: readonly number[]): number {
  return bytes <= 0 ? 0 : 1 + steps.filter((s) => bytes >= s).length;
}

export interface Spot {
  code: string;
  x: number;
  y: number;
}

export interface Merged {
  /** The countries that share this place, by code. */
  codes: string[];
  /** In pixels. */
  x: number;
  y: number;
}

/**
 * Where the numbers stand. Those that would be closer than `gap` pixels are one, in the middle of them. It only goes
 * by which countries there are, so nothing jumps when a speed changes.
 */
export function mergeSpots(spots: Spot[], scale: number, gap: number): Merged[] {
  const all = [...spots]
    .sort((a, b) => (a.code < b.code ? -1 : 1))
    .map((s) => ({ codes: [s.code], x: s.x * scale, y: s.y * scale }));
  for (;;) {
    let near = gap;
    let pair: [number, number] | null = null;
    for (let i = 0; i < all.length; i++) {
      for (let j = i + 1; j < all.length; j++) {
        const d = Math.hypot(all[i].x - all[j].x, all[i].y - all[j].y);
        if (d < near) [near, pair] = [d, [i, j]];
      }
    }
    if (pair === null) break;
    const [a, b] = [all[pair[0]], all[pair[1]]];
    const [n, m] = [a.codes.length, b.codes.length];
    all[pair[0]] = {
      codes: [...a.codes, ...b.codes].sort(),
      x: (a.x * n + b.x * m) / (n + m),
      y: (a.y * n + b.y * m) / (n + m),
    };
    all.splice(pair[1], 1);
  }
  return all.sort((a, b) => a.x - b.x || (a.codes[0] < b.codes[0] ? -1 : 1));
}
