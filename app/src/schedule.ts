// The hours a limit is in force. No Solid or Tauri imports, so tests can load it.
import { formatBytes } from "./format.ts";
import type { LimitStatus, Quota, Schedule } from "./types";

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

/** When a limit applies, to go after what it does: "after 5 GB a day, from 22:00 to 06:00, every day". */
export function whenText({ schedule, quota }: { schedule: Schedule | null; quota: Quota | null }): string | null {
  const parts = [
    // As it was typed, where `formatBytes` would say 5.0 GB.
    quota && `after ${formatQuota(quota.bytes)} GB a ${quota.period}`,
    schedule && `from ${scheduleText(schedule)}`,
  ].filter(Boolean);
  return parts.join(", ") || null;
}

/** What to say of a limit that is waiting for its hours or its quota. */
export function waitingText(rule: Pick<LimitStatus, "schedule" | "quota" | "used">): string {
  const parts: string[] = [];
  const { quota, schedule } = rule;
  const used = rule.used ?? 0;
  if (quota && used < quota.bytes) {
    const period = quota.period === "day" ? "today" : "this month";
    // What is left: what has been used would round up to the quota itself.
    parts.push(`after ${formatBytes(quota.bytes)} ${period} (${formatBytes(quota.bytes - used)} to go)`);
  }
  if (schedule) parts.push(`from ${scheduleText(schedule)}`);
  return parts.length === 0 ? "Off now." : `Off now. On ${parts.join(", ")}.`;
}

/** A quota as its field shows it, in GB. */
export function formatQuota(bytes: number): string {
  return String(Number((bytes / 1e9).toFixed(3)));
}

/** The bytes typed into the quota field, or `null` when they are no quota. */
export function quotaFromField(text: string): number | null {
  const typed = text.trim();
  if (!/^(\d+(\.\d*)?|\.\d+)$/.test(typed)) return null;
  const bytes = Math.round(Number(typed) * 1e9);
  // As MIN_QUOTA and MAX_QUOTA in sluice-core.
  return bytes >= 1e6 && bytes <= 1e15 ? bytes : null;
}

/** What to say of a limit that should be off and is still in force. */
export const STUCK_NOTE = "Should be off now, but is still in force.";

/** Why these cannot be saved, or `null` when they can. */
export function scheduleError(from: number | null, to: number | null, days: number): string | null {
  if (from === null || to === null) return "Enter both times.";
  if (from === to) return "The two times are the same.";
  return days === 0 ? "Choose at least one day." : null;
}
