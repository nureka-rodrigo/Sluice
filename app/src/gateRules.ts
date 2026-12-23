// A gate: how a limit looks as a plate in the wall, and what moving the plate asks for.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import type { RateUnit } from "./format.ts";
import { capFromSlider, capText, sliderFromCap } from "./limits.ts";
import { STUCK_NOTE, waitingText, whenText } from "./schedule.ts";
import type { LimitStatus, WholeLimit } from "./types";

/** What a plate can say of a limit. */
export interface Limit {
  blocked: boolean;
  /** Bytes per second of upload. */
  cap: number | null;
}

/** How far down a plate is when it is all the way down. All the way up is 0. */
export const SHUT = 1;
// Between these a plate is a cap. The ends are wider than a point, so they are easy to hit.
const CAP_FROM = 0.06;
const CAP_TO = 0.94;
const SLIDER = 1000;

export interface GateView {
  /** How far the plate is down, or `null` without one. */
  plate: number | null;
  /** Where the outline of a plate is: a limit that is not in effect, or not yet. */
  outline: number | null;
  /** The limit should be in effect and is not. */
  broken: boolean;
  /** The plate holds something back, so it wears the gate colour. */
  held: boolean;
  /** What a switch named "Block" says: blocked now, or as soon as its time comes. */
  on: boolean;
  /** What to say about it beside the app. */
  note: string | null;
}

const OPEN_WALL: GateView = { plate: null, outline: null, broken: false, held: false, on: false, note: null };

export function limitFrom(rule: LimitStatus | undefined): Limit {
  return { blocked: rule?.blocked ?? false, cap: rule?.up_bps ?? null };
}

export const NO_LIMIT: WholeLimit = { blocked: false, up_bps: null, schedule: null, quota: null };

export function wholeOf(rule: LimitStatus | undefined): WholeLimit {
  if (!rule) return NO_LIMIT;
  return { blocked: rule.blocked, up_bps: rule.up_bps, schedule: rule.schedule ?? null, quota: rule.quota ?? null };
}

/** The limit once the plate has moved. Its times and amount stay, until there is nothing left to wait for them. */
export function movedTo(all: WholeLimit, to: Limit): WholeLimit {
  return to.blocked || to.cap !== null ? { ...all, blocked: to.blocked, up_bps: to.cap } : NO_LIMIT;
}

export function sameLimit(a: WholeLimit, b: WholeLimit): boolean {
  return (
    a.blocked === b.blocked &&
    a.up_bps === b.up_bps &&
    a.schedule?.from === b.schedule?.from &&
    a.schedule?.to === b.schedule?.to &&
    a.schedule?.days === b.schedule?.days &&
    a.quota?.bytes === b.quota?.bytes &&
    a.quota?.period === b.quota?.period
  );
}

/** How far down the plate is for a cap. The lower, the slower. */
export function depthOf(cap: number): number {
  return CAP_FROM + (CAP_TO - CAP_FROM) * (1 - sliderFromCap(cap) / SLIDER);
}

const placeOf = (l: Limit) => (l.blocked ? SHUT : l.cap === null ? 0 : depthOf(l.cap));

/**
 * What the gate of an app shows. `able` is whether it can be limited at all, `asked` a change that is
 * not confirmed yet, `problem` why limits have no effect on this PC now.
 */
export function gateOf(able: boolean, rule: LimitStatus | undefined, asked: Limit | null, unit: RateUnit, problem?: string | null): GateView {
  if (!able) return OPEN_WALL;
  const limit = limitFrom(rule);
  const blocks = rule?.active === true;
  const caps = !blocks && limit.cap !== null && rule?.cap_active === true;
  const now: GateView = {
    plate: blocks ? SHUT : caps ? depthOf(limit.cap!) : 0,
    outline: null,
    broken: false,
    held: blocks || caps,
    on: blocks,
    note: blocks ? "Blocked" : caps ? `Uploads capped at ${capText(limit.cap!, unit)}` : null,
  };
  if (asked !== null) return { ...now, outline: placeOf(asked) };
  if (!rule) return now;
  if (rule.waiting) {
    if (now.held) return { ...now, note: STUCK_NOTE };
    return { ...now, plate: null, outline: placeOf(limit), on: limit.blocked, note: waitingText(rule) };
  }
  const missing = limit.blocked ? !blocks : limit.cap !== null && !caps;
  if (!missing) return now;
  const why = problem ?? "The limit is not in effect.";
  return {
    ...now,
    plate: now.held ? now.plate : null,
    outline: placeOf(limit),
    broken: true,
    note: `${limit.blocked ? "Not blocked" : "Not capped"}. ${why}`,
  };
}

const ROUND = [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10];

/** The nearest number people would have typed, in the unit they read. */
function roundCap(bps: number, unit: RateUnit): number {
  const per = unit === "bytes" ? 1 : 8;
  const shown = bps * per;
  const power = 10 ** Math.floor(Math.log10(shown));
  const near = ROUND.reduce((a, b) => (Math.abs(b * power - shown) < Math.abs(a * power - shown) ? b : a));
  // 64 Kbps, the lowest cap, is not one of them.
  return Math.max(8_000, Math.round((near * power) / per));
}

/** The limit that letting go of the plate at `depth` asks for. */
export function drop(depth: number, from: Limit, unit: RateUnit): Limit {
  if (depth > CAP_TO) return { ...from, blocked: true };
  if (depth < CAP_FROM) return { blocked: false, cap: null };
  const slider = SLIDER * (1 - (depth - CAP_FROM) / (CAP_TO - CAP_FROM));
  return { blocked: false, cap: roundCap(capFromSlider(slider), unit) };
}

/** What letting go will do, for beside the plate. */
export function said(from: Limit, to: Limit, unit: RateUnit): string {
  if (from.blocked !== to.blocked) return to.blocked ? "Block" : "Unblock";
  if (from.blocked) return "Blocked";
  if (from.cap === to.cap) return to.cap === null ? "No limit" : `Uploads capped at ${capText(to.cap, unit)}`;
  return to.cap === null ? "Remove the cap" : `Cap uploads at ${capText(to.cap, unit)}`;
}

/** The message once it is done: what holds now, and when. */
export function told(name: string, from: WholeLimit, to: WholeLimit, unit: RateUnit): string {
  const when = whenText(to);
  const all = (what: string) => `${[what, when].filter(Boolean).join(" ")}.`;
  if (to.blocked) return all(`${name} is blocked`);
  if (to.up_bps !== null) {
    const cap = capText(to.up_bps, unit);
    return from.blocked && from.up_bps === to.up_bps
      ? all(`${name} is unblocked. Its uploads stay capped at ${cap}`)
      : all(`${name} uploads at ${cap} at most`);
  }
  if (!from.blocked) return `The cap on ${name} is removed.`;
  return from.up_bps === null ? `${name} is unblocked.` : `The limits on ${name} are removed.`;
}
