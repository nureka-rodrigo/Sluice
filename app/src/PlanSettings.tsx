// The data plan: how much a month holds, and when the next one begins.
import { createEffect, createSignal, createUniqueId, For, on, onMount, Show } from "solid-js";
import Matter from "./Matter";
import { allowanceText, parseAllowance, planOutlook } from "./plan";
import { planStatus, readPlanStatus, rereadPlanStatus } from "./planStore";
import { prefs, prefsTrouble, savePlan } from "./prefsStore";
import Toggle from "./Toggle";
import type { Plan } from "./types";

const DAYS = Array.from({ length: 31 }, (_, i) => i + 1);
const HOURS = Array.from({ length: 24 }, (_, i) => i);
const REFUSAL = "Type a number of GB, such as 100.";

/** The arrow keys go the way the days and hours are laid out. A select by itself only knows next and last. */
const keysFor = (columns: number) => (e: KeyboardEvent) => {
  const option = e.target;
  const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
  if (step === undefined || !(option instanceof HTMLOptionElement)) return;
  e.preventDefault();
  option.closest("select")?.options[option.index + step]?.focus();
};

export default function PlanSettings() {
  const plan = () => prefs()?.plan ?? null;
  const save = (to: Partial<Plan>) => void savePlan(to).then((kept) => kept && rereadPlanStatus());
  onMount(() => void readPlanStatus());

  const allowance = createUniqueId();
  const note = createUniqueId();
  const day = createUniqueId();
  const hour = createUniqueId();
  const [typed, setTyped] = createSignal("");
  const [wrong, setWrong] = createSignal(false);
  createEffect(on(() => plan()?.allowance_bytes, (bytes) => bytes !== undefined && setTyped(allowanceText(bytes))));
  const saveAllowance = () => {
    const bytes = parseAllowance(typed());
    setWrong(bytes === null);
    if (bytes !== null) save({ allowance_bytes: bytes });
  };

  return (
    <Matter title="Data plan" setting="plan">
      <Toggle
        label="Keep track of a data plan"
        note="Counts internet traffic, and not what stays in your local network. Sluice tells you at 50%, 80% and 100% while it is open or next to the clock."
        trouble={prefsTrouble("plan")}
        checked={plan()?.enabled === true}
        disabled={plan() === null}
        onChange={(enabled) => save({ enabled })}
      />
      <Show when={plan()?.enabled}>
        <div class="plan">
          <div class="field">
            <label class="field__what" for={allowance}>A month holds</label>
            <input
              id={allowance}
              class="field__in plan__amount"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              value={typed()}
              aria-invalid={wrong()}
              aria-describedby={note}
              onInput={(e) => {
                setTyped(e.currentTarget.value);
                if (parseAllowance(typed()) !== null) setWrong(false);
              }}
              onChange={saveAllowance}
            />
            <span>GB</span>
          </div>
          <div class="field">
            <label class="field__what" for={day}>It starts on day</label>
            <select id={day} class="field__in field__in--days" onKeyDown={keysFor(7)} onChange={(e) => save({ reset_day: Number(e.currentTarget.value) })}>
              <For each={DAYS}>{(d) => <option value={d} selected={d === plan()?.reset_day}>{d}</option>}</For>
            </select>
            <label for={hour}>at</label>
            <select id={hour} class="field__in field__in--hours" onKeyDown={keysFor(4)} onChange={(e) => save({ reset_hour: Number(e.currentTarget.value) })}>
              <For each={HOURS}>{(h) => <option value={h} selected={h === plan()?.reset_hour}>{`${String(h).padStart(2, "0")}:00`}</option>}</For>
            </select>
          </div>
          <p class="note plan__note" classList={{ "plan__note--wrong": wrong() }} id={note} aria-live="polite">
            {wrong() ? REFUSAL : "1 GB is 1,000 MB, as most providers count it. In a shorter month it starts on the last day."}
          </p>
          <Show when={!wrong() && planStatus()}>{(s) => <p class="plan__now">{planOutlook(s())}</p>}</Show>
        </div>
      </Show>
    </Matter>
  );
}
