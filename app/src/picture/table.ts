// The table picture: every app, not only those that fit the river. No Solid, DOM or Tauri imports,
// so Node can run the tests.
import { plainName } from "../names.ts";
import type { HistoryApp } from "../types";
import type { Claim } from "./lanes.ts";

export interface TableRow {
  app: string;
  name: string;
  /** Bytes in the visible time. */
  weight: number;
  /** Bytes since midnight, or `null` while that is not known. */
  today: number | null;
}

/** Busiest now first, then by what they used today. `known` are apps that may have been silent. */
export function tableRows(claims: Claim[], known: { app: string; name: string }[], today: HistoryApp[] | null): TableRow[] {
  const used = new Map((today ?? []).map((a) => [a.app, a.up + a.down]));
  const rows = new Map<string, TableRow>();
  const add = (app: string, name: string, weight: number) => {
    if (rows.has(app)) return;
    rows.set(app, { app, name: plainName(app, name), weight, today: today === null ? null : (used.get(app) ?? 0) });
  };
  for (const c of claims) add(c.app, c.name, c.weight);
  for (const a of [...known, ...(today ?? [])]) add(a.app, a.name, 0);
  // The row without an app stands for all the small ones.
  const rest = (r: TableRow) => Number(r.app === "");
  return [...rows.values()].sort(
    (a, b) => rest(a) - rest(b) || b.weight - a.weight || (b.today ?? 0) - (a.today ?? 0) || a.name.localeCompare(b.name),
  );
}

/** `next` with everything that was already shown in the order it was in. */
export function keepPlaces(shown: string[], next: string[]): string[] {
  const there = new Set(next);
  const kept = shown.filter((app) => there.has(app));
  const had = new Set(kept);
  return [...kept, ...next.filter((app) => !had.has(app))];
}

/** An SVG path through `values`, of which `count` fill the box. The last one is at its right edge, and `peak` at its top. */
export function sparkLine(values: number[], count: number, { width, height }: { width: number; height: number }, peak: number): string {
  const short = (n: number) => Number(n.toFixed(1));
  const step = width / (count - 1);
  return values
    .map((v, i) => `${i ? "L" : "M"}${short(width - (values.length - 1 - i) * step)},${short(height - (peak > 0 ? (v / peak) * height : 0))}`)
    .join("");
}
