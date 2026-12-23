// Which alerts are news. No Solid, DOM or Tauri imports, so Node can run the tests.
import type { Alert } from "./types";

/** What the user has seen. Alerts have rising numbers. */
export interface Read {
  /** Every alert up to this number. */
  below: number;
  /** And these. */
  ids: number[];
}

export const NOTHING_READ: Read = { below: 0, ids: [] };

const DAY = 86_400;

/** `alerts` that were not seen, in the same order. */
export function unread(alerts: Alert[], read: Read): Alert[] {
  return alerts.filter((a) => a.id > read.below && !read.ids.includes(a.id));
}

/** One was put away. Numbers of alerts that are gone from the list are forgotten. */
export function readOne(read: Read, alert: Alert, alerts: Alert[]): Read {
  const listed = new Set(alerts.map((a) => a.id));
  return { below: read.below, ids: [...new Set([...read.ids.filter((id) => listed.has(id)), alert.id])] };
}

/** The log was opened. The same record when that is no news, or an effect that calls this would never end. */
export function readAll(read: Read, alerts: Alert[]): Read {
  const below = Math.max(read.below, ...alerts.map((a) => a.id));
  return below === read.below && read.ids.length === 0 ? read : { below, ids: [] };
}

/**
 * Where to start on a PC that has alerts from before: the last day is news and the rest is not. `null`
 * without any, as the list is empty too while the service has not answered yet.
 */
export function startReading(alerts: Alert[], nowS: number): Read | null {
  if (alerts.length === 0) return null;
  return readAll(NOTHING_READ, alerts.filter((a) => a.at < nowS - DAY));
}

/** Reads what was saved, or `null` when nothing usable was. */
export function parseRead(raw: string | null): Read | null {
  try {
    const v = JSON.parse(raw ?? "null");
    const whole = (n: unknown) => Number.isSafeInteger(n);
    return whole(v?.below) && Array.isArray(v.ids) && v.ids.every(whole) ? { below: v.below, ids: v.ids } : null;
  } catch {
    return null;
  }
}
