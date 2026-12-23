// Times of the past in words: under a picture, and for the step that is read.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { formatClock } from "../format.ts";

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
/** More than these would not be read. */
const MOST_MARKS = 8;

export interface Mark {
  t: number;
  text: string;
}

const secs = (d: Date) => d.getTime() / 1000;
const dateOf = (t: number) => new Date(t * 1000);
export const clock = (t: number) => formatClock(t * 1000);

const say = (d: Date, how: Intl.DateTimeFormatOptions) => d.toLocaleDateString("en-US", how);

/** "Dec 14", with the year when it is not this one. */
export function dateText(d: Date, now: Date): string {
  const year = d.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return say(d, { month: "short", day: "numeric", year });
}

/** Whole days from one date to another, by the calendar. */
export function daysBetween(a: Date, b: Date): number {
  const noon = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate(), 12).getTime();
  return Math.round((noon(b) - noon(a)) / (DAY * 1000));
}

/**
 * The midnight that `t` stands for. The service counts all days with the clock of now, so those on the
 * other side of a clock change begin an hour early or late.
 */
export function midnightNear(t: number): number {
  const noon = dateOf(t + DAY / 2);
  return secs(new Date(noon.getFullYear(), noon.getMonth(), noon.getDate()));
}

/** Where a picture of this time has a label, newest first. Days and months have theirs in their middle. */
export function timeMarks(from: number, to: number): Mark[] {
  const span = to - from;
  const marks: Mark[] = [];
  const add = (d: Date, text: string) => {
    const t = secs(d);
    if (t >= from && t <= to) marks.push({ t, text });
  };
  const [first, last] = [dateOf(from), dateOf(to)];
  const [year, month, day] = [last.getFullYear(), last.getMonth(), last.getDate()];

  const minutes = [1, 2, 5, 10, 15, 30, 60, 120, 180, 360, 720].find((m) => span <= m * MINUTE * MOST_MARKS);
  if (minutes !== undefined) {
    // Counted from midnight, so that they are round on any day.
    const back = daysBetween(first, last);
    for (let d = 0; d <= back; d++) {
      for (let m = Math.floor((24 * 60 - 1) / minutes) * minutes; m >= 0; m -= minutes) {
        const at = new Date(year, month, day - d, 0, m);
        add(at, clock(secs(at)));
      }
    }
    return marks;
  }

  const days = [1, 2, 7, 14].find((n) => span <= n * DAY * MOST_MARKS);
  if (days !== undefined) {
    // Weeks are told by their Monday.
    const skip = days >= 7 ? (last.getDay() + 6) % 7 : 0;
    for (let d = skip; d * DAY <= span + DAY; d += days) {
      const at = new Date(year, month, day - d, 12);
      add(at, say(at, days === 1 ? { weekday: "short" } : { month: "short", day: "numeric" }));
    }
    return marks;
  }

  for (let m = 0; m * 28 * DAY <= span + 31 * DAY; m++) {
    const at = new Date(year, month - m, 15, 12);
    add(at, say(at, { month: "short" }));
  }
  return marks;
}

const atMidnight = (d: Date) => d.getHours() === 0 && d.getMinutes() === 0;

/** A step of time, as "11:15 to 11:30" or "Tue, Dec 15". */
export function stepText(from: number, until: number, now: Date): string {
  const [first, end] = [dateOf(from), dateOf(until)];
  const ago = daysBetween(first, now);
  const day = ago === 0 ? "Today" : ago === 1 ? "Yesterday" : `${say(first, { weekday: "short" })}, ${dateText(first, now)}`;
  if (atMidnight(first) && atMidnight(end)) {
    const last = dateOf(until - 1);
    return daysBetween(first, last) === 0 ? day : `${dateText(first, now)} to ${dateText(last, now)}`;
  }
  const time = until - from <= MINUTE ? clock(from) : `${clock(from)} to ${clock(until)}`;
  return ago === 0 ? time : `${day}, ${time}`;
}

/** What an amount is for, as in "50 MB per minute". */
export function eachText(step: number): string {
  const [size, name] = [[7 * DAY, "week"], [DAY, "day"], [HOUR, "hour"], [MINUTE, "minute"]].find(([s]) => step >= (s as number)) as [number, string];
  return step === size ? `per ${name}` : `per ${step / size} ${name}s`;
}
