// The limit editor on an app's page: what is chosen there before it is saved.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import type { RateUnit } from "./format.ts";
import { depthOf, drop, NO_LIMIT, sameLimit, SHUT } from "./gateRules.ts";
import { capFromField, capRefusal, capText, capToField, fieldUnit, MIN_CAP, SLIDER_CAP } from "./limits.ts";
import { formatQuota, fromClock, quotaFromField, scheduleError, toClock, whenText } from "./schedule.ts";
import type { Quota, WholeLimit } from "./types";

export interface Draft {
  hold: "none" | "cap" | "block";
  /** The cap as typed, and in bytes per second, or `null` when it says none. */
  capText: string;
  cap: number | null;
  /** The last cap that could be read. The plate stays there while another is being typed. */
  seat: number | null;
  /** Only at certain times. */
  timed: boolean;
  from: string;
  to: string;
  days: number;
  /** Only after it has used an amount. */
  metered: boolean;
  /** In GB, as typed. */
  amount: string;
  period: Quota["period"];
  /** An amount the field rounds, for as long as the field is left alone. */
  exact: { amount: string; bytes: number } | null;
}

export function draftOf({ blocked, up_bps, schedule, quota }: WholeLimit, unit: RateUnit): Draft {
  const amount = quota ? formatQuota(quota.bytes) : "5";
  return {
    hold: blocked ? "block" : up_bps === null ? "none" : "cap",
    capText: up_bps === null ? "" : capToField(up_bps, unit),
    cap: up_bps,
    seat: up_bps,
    timed: schedule !== null,
    from: toClock(schedule?.from ?? 22 * 60),
    to: toClock(schedule?.to ?? 6 * 60),
    days: schedule?.days ?? 0b1111111,
    metered: quota !== null,
    amount,
    period: quota?.period ?? "day",
    exact: quota && { amount, bytes: quota.bytes },
  };
}

/** The same choice once speeds are shown in another unit. */
export function inUnit(d: Draft, unit: RateUnit): Draft {
  return d.cap === null ? d : { ...d, capText: capToField(d.cap, unit) };
}

const bytesOf = (d: Draft) => (d.exact?.amount === d.amount ? d.exact.bytes : quotaFromField(d.amount));

/** What saving asks for, or `null` while something cannot be read. */
export function chosen(d: Draft): WholeLimit | null {
  if (d.hold === "none") return NO_LIMIT;
  if (d.hold === "cap" && d.cap === null) return null;
  const [from, to, bytes] = [fromClock(d.from), fromClock(d.to), bytesOf(d)];
  if (d.timed && scheduleError(from, to, d.days) !== null) return null;
  if (d.metered && bytes === null) return null;
  return {
    blocked: d.hold === "block",
    up_bps: d.cap,
    schedule: d.timed ? { from: from!, to: to!, days: d.days } : null,
    quota: d.metered ? { bytes: bytes!, period: d.period } : null,
  };
}

/** Whether its times run on into the next day. */
export function overnight(d: Draft): boolean {
  const [from, to] = [fromClock(d.from), fromClock(d.to)];
  return d.timed && from !== null && to !== null && to !== 0 && from > to;
}

/** Whether there is anything to save. */
export function differs(d: Draft, from: WholeLimit): boolean {
  const limit = chosen(d);
  return limit === null || !sameLimit(limit, from);
}

/** What is wrong with what is in use, field by field. */
export function refusals(d: Draft, unit: RateUnit): { cap: string | null; times: string | null; amount: string | null } {
  const used = d.hold !== "none";
  return {
    cap: d.hold === "cap" && d.cap === null ? capRefusal(d.capText, unit) : null,
    times: used && d.timed ? scheduleError(fromClock(d.from), fromClock(d.to), d.days) : null,
    amount: used && d.metered && bytesOf(d) === null ? "Type an amount of at least 0.001 GB, with a full stop for decimals." : null,
  };
}

/** How far down the plate of the large gate is. */
export function plateOf(d: Draft): number {
  if (d.hold === "block") return SHUT;
  return d.hold === "cap" && d.seat !== null ? depthOf(d.seat) : 0;
}

const withCap = (d: Draft, cap: number, unit: RateUnit): Draft => ({
  ...d,
  hold: "cap",
  capText: capToField(cap, unit),
  cap,
  seat: cap,
});

/** The plate was pulled to this depth. */
export function pull(d: Draft, depth: number, unit: RateUnit): Draft {
  const to = drop(depth, { blocked: false, cap: d.cap }, unit);
  if (to.blocked) return { ...d, hold: "block" };
  return to.cap === null ? { ...d, hold: "none" } : withCap(d, to.cap, unit);
}

/**
 * Where a move of the plate that began at `before` has got to. Once it shuts the gate, the cap is the
 * one from before again: those that it passed on its way down were not chosen.
 */
export function settle(d: Draft, before: Draft): Draft {
  return d.hold === "block" ? { ...d, capText: before.capText, cap: before.cap, seat: before.seat } : d;
}

/** Something was typed in the cap's field. */
export function typeCap(d: Draft, text: string, unit: RateUnit): Draft {
  const cap = capFromField(text, unit);
  const hold = text.trim() === "" && d.hold !== "cap" ? d.hold : "cap";
  return { ...d, hold, capText: text, cap, seat: cap ?? d.seat };
}

/** The caps the arrow keys stop at, fastest first, in bytes per second. */
function rungs(unit: RateUnit): number[] {
  const list: number[] = [];
  for (let power = 1000; power >= 0.001; power /= 10) {
    for (const m of [5, 2, 1]) {
      const bps = Math.round(m * power * fieldUnit(unit));
      if (bps > MIN_CAP && bps <= SLIDER_CAP) list.push(bps);
    }
  }
  return [...list, MIN_CAP];
}

/** `n` stops further down, or up when it is less than 0. */
export function step(d: Draft, n: number, unit: RateUnit): Draft {
  const caps = rungs(unit);
  let next = d;
  for (let i = 0; i < Math.abs(n); i++) next = one(next, n > 0, caps, unit);
  return next;
}

function one(d: Draft, down: boolean, caps: number[], unit: RateUnit): Draft {
  // A gate whose number cannot be read counts as open.
  const at = d.hold === "block" ? 0 : d.hold === "cap" && d.seat !== null ? d.seat : Infinity;
  if (down ? at === 0 : at === Infinity) return d;
  const cap = down ? caps.find((c) => c < at) : caps.findLast((c) => c > at);
  if (cap !== undefined) return withCap(d, cap, unit);
  return { ...d, hold: down ? "block" : "none" };
}

/** What stands beside the large gate. */
export function marksFor(unit: RateUnit): { depth: number; text: string }[] {
  const caps = unit === "bytes" ? [10_000_000, 1_000_000, 100_000, 10_000] : [12_500_000, 1_250_000, 125_000, 12_500];
  return [
    { depth: 0, text: "No limit" },
    ...caps.map((cap) => ({ depth: depthOf(cap), text: capText(cap, unit) })),
    { depth: SHUT, text: "Block" },
  ];
}

/** What saving does, in one line. */
export function sentence(limit: WholeLimit, unit: RateUnit): string {
  if (!limit.blocked && limit.up_bps === null) return "Remove the limit";
  const what = limit.blocked ? "Block" : `Cap uploads at ${capText(limit.up_bps!, unit)}`;
  return [what, whenText(limit)].filter(Boolean).join(" ");
}
