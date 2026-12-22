// The hours a limit is in force. No Solid or Tauri imports, so tests can load it.
import type { Schedule } from "./types";

export const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EVERY_DAY = 0b1111111;
const WEEKDAYS = 0b0011111;
const WEEKEND = 0b1100000;

/** Minutes after midnight as "22:05". */
export function toClock(minutes: number): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`;
}

/** The minutes a time field holds, or `null` when it holds no time. */
export function fromClock(text: string): number | null {
  const found = /^(\d\d):(\d\d)/.exec(text);
  if (!found) return null;
  const [hour, minute] = [Number(found[1]), Number(found[2])];
  return hour < 24 && minute < 60 ? hour * 60 + minute : null;
}

function daysText(days: number): string {
  if (days === EVERY_DAY) return "every day";
  if (days === WEEKDAYS) return "Monday to Friday";
  if (days === WEEKEND) return "weekends";
  return DAYS.filter((_, i) => days & (1 << i)).join(", ");
}

export function scheduleText(s: Schedule): string {
  return `${toClock(s.from)} to ${toClock(s.to)}, ${daysText(s.days)}`;
}

/** What to say of a limit that is outside its hours. */
export function waitingText(s: Schedule): string {
  return `Off now. On from ${scheduleText(s)}.`;
}

/** What to say of a limit that should be off and is still in force. */
export const STUCK_NOTE = "Should be off now, but is still in force.";

/** Why these cannot be saved, or `null` when they can. */
export function scheduleError(from: number | null, to: number | null, days: number): string | null {
  if (from === null || to === null) return "Enter both times.";
  if (from === to) return "The two times are the same.";
  return days === 0 ? "Choose at least one day." : null;
}
