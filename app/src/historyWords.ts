// What History says at its top: how much, when, and what it mostly was.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { formatBytes } from "./format.ts";
import type { RangeId } from "./historyData.ts";
import { plainName } from "./names.ts";
import { clock, dateText, daysBetween } from "./picture/times.ts";
import type { Selection } from "./scrubberData.ts";
import type { HistoryApp } from "./types";

const WHOLE: Record<RangeId, { last: string; all: string }> = {
  "5m": { last: "5 minutes", all: "all 5 minutes" },
  "1h": { last: "hour", all: "the whole hour" },
  "24h": { last: "24 hours", all: "all 24 hours" },
  "7d": { last: "7 days", all: "all 7 days" },
  "30d": { last: "30 days", all: "all 30 days" },
  "1y": { last: "year", all: "the whole year" },
};

/** What the button says that leaves a part for all of the range. */
export const wholeText = (range: RangeId) => `Show ${WHOLE[range].all}`;

/** The time on show, to come after an amount. `byDay` is whether it is made of whole days. */
export function periodText(range: RangeId, part: Selection | null, byDay: boolean, now: Date): string {
  if (part === null) return `in the last ${WHOLE[range].last}`;
  const first = new Date(part.from * 1000);
  // The end is not part of it any more.
  const last = part.to === null ? now : new Date(part.to * 1000 - 1);
  const oneDay = daysBetween(first, last) === 0;
  const ago = daysBetween(first, now);
  const date = (d: Date) => dateText(d, now);
  const day = ago === 1 ? "yesterday" : `on ${date(first)}`;
  if (byDay) {
    if (oneDay) return ago === 0 ? "today" : day;
    return part.to === null ? `since ${date(first)}` : `from ${date(first)} to ${date(last)}`;
  }
  const midnight = first.getHours() + first.getMinutes() === 0;
  if (part.to === null && ago === 0 && midnight) return "today";
  if (part.to === null) return ago === 0 ? `since ${clock(part.from)}` : `since ${date(first)}, ${clock(part.from)}`;
  if (!oneDay) return `from ${date(first)}, ${clock(part.from)} to ${date(new Date(part.to * 1000))}, ${clock(part.to)}`;
  const [start, end] = [clock(part.from), clock(part.to)];
  return ago === 0 ? `between ${start} and ${end}` : `${day}, ${start} to ${end}`;
}

/** One end of a part, by the clock or by the day. A day counts up to the midnight it ends at. */
export function edgeText(t: number, which: "from" | "to", byDay: boolean, now: Date): string {
  const d = new Date(t * 1000 - (byDay && which === "to" ? 1 : 0));
  if (byDay) return dateText(d, now);
  return daysBetween(d, now) === 0 ? clock(t) : `${dateText(d, now)}, ${clock(t)}`;
}

export const historyTitle = (bytes: number, when: string) => `${bytes === 0 ? "No traffic" : formatBytes(bytes)} ${when}`;

/** This much of all is most of it. */
const MOST = 0.6;

/** The app that most of it was, or nothing when it was many. */
export function mostlyText(apps: HistoryApp[]): string {
  const size = (a: HistoryApp) => a.up + a.down;
  const all = apps.reduce((n, a) => n + size(a), 0);
  if (all === 0) return "";
  const first = apps.reduce((a, b) => (size(b) > size(a) ? b : a));
  // The row without an app stands for many small ones.
  if (first.app === "" || size(first) < MOST * all) return "";
  return `${size(first) === all ? "All of it" : "Mostly"} ${plainName(first.app, first.name)}`;
}
