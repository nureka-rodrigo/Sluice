// The sentence at the top of History: how much, when, and what it mostly was.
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
  if (part.to === null) return ago === 0 ? `since ${clock(part.from)}` : `since ${date(first)}, ${clock(part.from)}`;
  if (!oneDay) return `from ${date(first)}, ${clock(part.from)} to ${date(new Date(part.to * 1000))}, ${clock(part.to)}`;
  const between = `between ${clock(part.from)} and ${clock(part.to)}`;
  return ago === 0 ? between : `${day} ${between}`;
}

/** This much of all is most of it. */
const MOST = 0.6;

export function historyTitle(apps: HistoryApp[], when: string): string {
  const size = (a: HistoryApp) => a.up + a.down;
  const all = apps.reduce((n, a) => n + size(a), 0);
  if (all === 0) return `No traffic ${when}`;
  const first = apps.reduce((a, b) => (size(b) > size(a) ? b : a));
  const amount = `${formatBytes(all)} ${when}`;
  // The row without an app stands for many small ones.
  if (first.app === "" || size(first) < MOST * all) return amount;
  return `${amount}, ${size(first) === all ? "all of it" : "mostly"} ${plainName(first.app, first.name)}`;
}
