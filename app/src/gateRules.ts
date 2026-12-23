// A gate: how a limit looks as a plate in the wall, and what moving the plate asks for.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import type { RateUnit } from "./format.ts";
import { capFromSlider, capText, sliderFromCap } from "./limits.ts";
import { STUCK_NOTE, waitingText } from "./schedule.ts";
import type { LimitChange, LimitStatus } from "./types";

/** What an app is held to. */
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
  // A change is one question from Windows, so a blocked app is only unblocked and keeps its cap.
  if (from.blocked) return depth > CAP_TO ? from : { ...from, blocked: false };
  if (depth > CAP_TO) return { ...from, blocked: true };
  if (depth < CAP_FROM) return { blocked: false, cap: null };
  const slider = SLIDER * (1 - (depth - CAP_FROM) / (CAP_TO - CAP_FROM));
  return { blocked: false, cap: roundCap(capFromSlider(slider), unit) };
}

/** The change that takes an app from one limit to the other, or `null` when they are the same. */
export function ask(app: string, from: Limit, to: Limit): LimitChange | null {
  if (from.blocked !== to.blocked) return { kind: to.blocked ? "block" : "unblock", app };
  if (from.cap === to.cap) return null;
  return to.cap === null ? { kind: "uncap", app } : { kind: "cap", app, up_bps: to.cap };
}

/** What takes a change back, given the limit before it. `null` for a change that is not to one app's limit. */
export function opposite(change: LimitChange, before: Limit): LimitChange | null {
  if (!("app" in change)) return null;
  const { app } = change;
  switch (change.kind) {
    case "block":
      return { kind: "unblock", app };
    case "unblock":
      return { kind: "block", app };
    case "cap":
    case "uncap":
      return before.cap === null ? { kind: "uncap", app } : { kind: "cap", app, up_bps: before.cap };
    default:
      return null;
  }
}

/** What letting go will do, for beside the plate. */
export function said(from: Limit, to: Limit, unit: RateUnit): string {
  if (from.blocked !== to.blocked) return to.blocked ? "Block" : "Unblock";
  if (from.blocked) return "Blocked";
  if (from.cap === to.cap) return to.cap === null ? "No limit" : `Uploads capped at ${capText(to.cap, unit)}`;
  return to.cap === null ? "Remove the cap" : `Cap uploads at ${capText(to.cap, unit)}`;
}

/** The message once it is done. */
export function told(name: string, from: Limit, to: Limit, unit: RateUnit): string {
  if (to.blocked && !from.blocked) return `${name} is blocked.`;
  if (from.blocked && !to.blocked) {
    return to.cap === null ? `${name} is unblocked.` : `${name} is unblocked. Its uploads stay capped at ${capText(to.cap, unit)}.`;
  }
  return to.cap === null ? `The cap on ${name} is removed.` : `${name} uploads at ${capText(to.cap, unit)} at most.`;
}
