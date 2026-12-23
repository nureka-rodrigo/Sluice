// What the Limits screen says of each limit, and at which hours of the day it holds.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { formatBytes, type RateUnit } from "./format.ts";
import { capText, limitable, programOf } from "./limits.ts";
import { STUCK_NOTE, toClock, whenText } from "./schedule.ts";
import type { AppStat, HistoryApp, LimitStatus, Schedule } from "./types";

/** Minutes in a day. */
export const DAY = 1440;
const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/** A stretch of time, in minutes after midnight today. */
export interface Span {
  from: number;
  to: number;
}

export const minuteOf = (now: Date): number => now.getHours() * 60 + now.getMinutes();
/** As the days of a schedule count: 0 is Monday. */
const dayOf = (now: Date) => (now.getDay() + 6) % 7;

/** As `Schedule::covers` in sluice-core: hours that end before they start go on into the next day. */
function hoursOn(s: Schedule, day: number): Span[] {
  const on = (d: number) => (s.days & (1 << ((d + 7) % 7))) !== 0;
  if (s.from < s.to) return on(day) ? [{ from: s.from, to: s.to }] : [];
  const spans: Span[] = [];
  if (on(day - 1) && s.to > 0) spans.push({ from: 0, to: s.to });
  if (on(day)) spans.push({ from: s.from, to: DAY });
  return spans;
}

/** When a limit holds today, by its hours. Without any it is all day. */
export function hoursToday(schedule: Schedule | null | undefined, now: Date): Span[] {
  return schedule ? hoursOn(schedule, dayOf(now)) : [{ from: 0, to: DAY }];
}

/** The hours that are on or still to come, joined where one day goes over into the next. */
function ahead(s: Schedule, now: Date): Span[] {
  const all: Span[] = [];
  for (let day = 0; day <= 8; day++) {
    for (const h of hoursOn(s, dayOf(now) + day)) {
      const [from, to] = [day * DAY + h.from, day * DAY + h.to];
      const last = all[all.length - 1];
      if (last?.to === from) last.to = to;
      else all.push({ from, to });
    }
  }
  return all.filter((h) => h.to > minuteOf(now));
}

/** "17:00", "midnight", "08:00 tomorrow", "Saturday, 08:00". */
function timeText(at: number, now: Date): string {
  if (at === DAY) return "midnight";
  const days = Math.floor(at / DAY);
  const clock = toClock(at % DAY);
  if (days === 0) return clock;
  if (days === 1) return `${clock} tomorrow`;
  return `${days === 7 ? "next " : ""}${WEEKDAYS[(dayOf(now) + days) % 7]}, ${clock}`;
}

/** What a limit does, and when: "Blocked from 17:00 to 00:00, every day". */
export function holdsText(rule: LimitStatus, unit: RateUnit): string {
  const what = rule.blocked
    ? rule.for_new ? "Blocked for being new" : "Blocked"
    : `Uploads capped at ${capText(rule.up_bps ?? 0, unit)}`;
  return [what, whenText({ schedule: rule.schedule ?? null, quota: rule.quota ?? null })].filter(Boolean).join(" ");
}

/** Something is held back now, whether or not it should be. */
export const inEffect = (rule: LimitStatus): boolean => (rule.blocked ? rule.active : rule.cap_active) || (rule.waiting === true && (rule.active || rule.cap_active));

/** Whether a limit holds now, and until when. `why` is what keeps limits from working on this PC. */
export function stateText(rule: LimitStatus, why: string | null, now: Date): string {
  const next = rule.schedule ? ahead(rule.schedule, now)[0] : null;
  const isHour = !next || next.from <= minuteOf(now);
  if (rule.waiting) {
    if (inEffect(rule)) return STUCK_NOTE;
    const left = rule.quota ? Math.max(0, rule.quota.bytes - (rule.used ?? 0)) : 0;
    if (!isHour) return `Off until ${timeText(next!.from, now)}${left > 0 ? " at the earliest" : ""}`;
    return left > 0 ? `Off for another ${formatBytes(left)}` : "Off now";
  }
  if (!inEffect(rule)) return why ? `Not in effect. ${why}` : "Not in effect";
  // Its hours are over and the service has not come to it yet.
  if (!isHour) return "On now";
  const ends: number[] = next ? [next.to] : [];
  if (rule.quota?.period === "day") ends.push(DAY);
  const monthEnds = (new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate() - now.getDate() + 1) * DAY;
  if (rule.quota?.period === "month") ends.push(monthEnds);
  if (ends.length === 0) return "On all the time";
  const end = Math.min(...ends);
  return `On until ${end === monthEnds && end > DAY && rule.quota?.period === "month" ? "the end of the month" : timeText(end, now)}`;
}

/** How much of its amount an app has used, or `null` when its limit has none. */
export function amountText({ quota, used = 0 }: LimitStatus): { share: number; text: string } | null {
  if (!quota) return null;
  const period = quota.period === "day" ? "today" : "this month";
  return { share: Math.min(1, used / quota.bytes), text: `${formatBytes(used)} of ${formatBytes(quota.bytes)} used ${period}` };
}

/** "4 limits, 2 in effect now". */
export function limitsTitle(rules: LimitStatus[]): string {
  const [all, on] = [rules.length, rules.filter(inEffect).length];
  if (all === 0) return "No limits";
  if (all === 1) return `1 limit, ${on ? "" : "not "}in effect now`;
  return `${all} limits, ${on === 0 ? "none" : on < all ? on : all === 2 ? "both" : "all"} in effect now`;
}

/** Every app that could have a limit and has none, in any of its versions, the busiest first. `past` is what was used, `live` who is there now. */
export function notLimited(live: AppStat[], past: HistoryApp[], limited: Iterable<string>): { app: string; name: string; bytes: number }[] {
  const all = new Map(past.map((a) => [a.app, { app: a.app, name: a.name, bytes: a.up + a.down }]));
  for (const { app, name } of live) if (!all.has(app)) all.set(app, { app, name, bytes: 0 });
  const held = new Set([...limited].map(programOf));
  return [...all.values()].filter((a) => !held.has(programOf(a.app)) && limitable(a.app)).sort((a, b) => b.bytes - a.bytes || a.name.localeCompare(b.name));
}
