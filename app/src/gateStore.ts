// Gates in motion: a plate being dragged, a change Windows is asked for, and all of them falling
// when everything is cut off.
import { createSignal } from "solid-js";
import { learnGates } from "./gateHint.ts";
import { gateOf, limitFrom, movedTo, sameLimit, SHUT, told, wholeOf, type GateView, type Limit } from "./gateRules.ts";
import { limitable, limitOf, programOf } from "./limits.ts";
import { changeLimit, limits, lockdown, pending } from "./limitsStore.ts";
import { plainName } from "./names.ts";
import { rateUnit } from "./rateUnitStore.ts";
import type { WholeLimit } from "./types";

/** The plate the user has hold of, and how far down it is. */
export const [dragged, setDragged] = createSignal<{ app: string; depth: number } | null>(null);

const [asked, setAsked] = createSignal<{ app: string; to: WholeLimit } | null>(null);

/** True while every program is cut off. */
export const cutOff = () => lockdown().rules === "on";

export const limitNow = (app: string): Limit => limitFrom(limitOf(limits(), app));
const wholeNow = (app: string): WholeLimit => wholeOf(limitOf(limits(), app));

/** What the gate of an app shows. `cut` is whether its plate has fallen with all the others. */
export function gateFor(app: string, cut = cutOff()): GateView {
  const rule = limitOf(limits(), app);
  const change = asked();
  const problem = rule?.blocked ? limits()?.problem : limits()?.cap_problem;
  const wanted = change !== null && programOf(change.app) === programOf(app) ? { blocked: change.to.blocked, cap: change.to.up_bps } : null;
  const view = gateOf(limitable(app), rule, wanted, rateUnit(), problem);
  return cut ? { ...view, plate: SHUT, outline: null, broken: false, held: true } : view;
}

/** Whether limits can be changed at all now. */
export const canChange = () => limits() !== null && pending() === null;

/** The plate was moved, by hand or with a click. */
export const moveTo = (app: string, name: string, to: Limit) => setLimit(app, name, movedTo(wholeNow(app), to));

/** Asks Windows for a new limit, and offers the way back once it is there. Whether it is. */
export async function setLimit(app: string, name: string, to: WholeLimit): Promise<boolean> {
  const from = wholeNow(app);
  // All versions of a program have one limit, and a row of the past may be about an older one.
  const holder = limitOf(limits(), app)?.app ?? app;
  // Asking for what is already set is trying again: a limit can be set and not be in effect.
  if (!canChange() || (sameLimit(from, to) && !gateFor(app, false).broken)) return false;
  const shown = plainName(app, name);
  setAsked({ app: holder, to });
  const done = await changeLimit({ kind: "set", app: holder, limit: to }, shown, undefined, {
    text: told(shown, from, to, rateUnit()),
    undo: () => void setLimit(holder, name, from),
  });
  setAsked(null);
  if (done) learnGates();
  return done;
}
