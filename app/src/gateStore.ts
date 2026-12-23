// Gates in motion: a plate being dragged, a change Windows is asked for, and all of them falling
// when everything is cut off.
import { batch, createSignal } from "solid-js";
import { ask, gateOf, limitFrom, SHUT, told, type GateView, type Limit } from "./gateRules.ts";
import { limitable, limitOf } from "./limits.ts";
import { changeLimit, limits, lockdown, pending } from "./limitsStore.ts";
import { plainName } from "./names.ts";
import { rateUnit } from "./rateUnitStore.ts";

/** The plate the user has hold of, and how far down it is. */
export const [dragged, setDragged] = createSignal<{ app: string; depth: number } | null>(null);

const [asked, setAsked] = createSignal<{ app: string; to: Limit } | null>(null);

/** True while every program is cut off. */
export const cutOff = () => lockdown().rules === "on";

export const limitNow = (app: string): Limit => limitFrom(limitOf(limits(), app));

/** What the gate of an app shows. `cut` is whether its plate has fallen with all the others. */
export function gateFor(app: string, cut = cutOff()): GateView {
  const rule = limitOf(limits(), app);
  const change = asked();
  const problem = rule?.blocked ? limits()?.problem : limits()?.cap_problem;
  const view = gateOf(limitable(app), rule, change?.app === app ? change.to : null, rateUnit(), problem);
  return cut ? { ...view, plate: SHUT, outline: null, broken: false, held: true } : view;
}

/** Whether limits can be changed at all now. */
export const canChange = () => limits() !== null && pending() === null;

/** Asks Windows for a new limit, and offers the way back once it is there. */
export async function moveTo(app: string, name: string, to: Limit): Promise<void> {
  const from = limitNow(app);
  // Asking for what is already set is trying again: a limit can be set and not be in effect.
  const change = ask(app, from, to) ?? (to.blocked ? ({ kind: "block", app } as const) : null);
  if (change === null || !canChange()) return;
  const shown = plainName(app, name);
  setAsked({ app, to });
  await changeLimit(change, shown, undefined, {
    text: told(shown, from, to, rateUnit()),
    undo: () => void moveTo(app, name, from),
  });
  batch(() => setAsked(null));
}
