// The limit of one app with everything it can say: a block or a cap, its times, and an amount that is
// used first. What is chosen here is a draft until it is saved, in one change and one question.
import { createEffect, createMemo, createSignal, createUniqueId, For, on, Show, untrack, type JSX } from "solid-js";
import Choice from "./Choice";
import { formatBytes } from "./format";
import { NO_LIMIT, sameLimit, wholeOf } from "./gateRules";
import { canChange, gateFor, setLimit } from "./gateStore";
import { chosen, differs, draftOf, inUnit, marksFor, overnight, plateOf, pull, refusals, sentence, settle, step, typeCap, type Draft } from "./limitDraft";
import { capText, limitOf } from "./limits";
import { limits } from "./limitsStore";
import { rateUnit } from "./rateUnitStore";
import { DAYS } from "./schedule";
import TallGate from "./TallGate";
import type { Quota, WholeLimit } from "./types";

const FULL_DAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/** The draft of an app's limit. It follows the limit until something is chosen. */
export function createEdit(app: string, name: string) {
  // One failed read must not look like a limit that is gone.
  const saved = createMemo<WholeLimit>((was) => (limits() === null ? was : wholeOf(limitOf(limits(), app))), NO_LIMIT, { equals: sameLimit });
  let from = untrack(saved);
  const [draft, change] = createSignal<Draft>(draftOf(from, untrack(rateUnit)));
  const start = () => {
    from = saved();
    change(draftOf(from, rateUnit()));
  };
  createEffect(on(saved, () => !differs(untrack(draft), from) && untrack(start), { defer: true }));
  createEffect(on(rateUnit, (unit) => void change((d) => inUnit(d, unit)), { defer: true }));

  const limit = createMemo(() => chosen(draft()));
  const wrong = createMemo(() => refusals(draft(), rateUnit()));
  return {
    app,
    draft,
    change,
    wrong,
    changed: () => differs(draft(), saved()),
    ready: () => limit() !== null && canChange(),
    /** What saving does, or what stands in its way. */
    will: () => (limit() === null ? (Object.values(wrong()).find((w) => w !== null) ?? "") : sentence(limit()!, rateUnit())),
    cancel: start,
    save: async () => {
      if (limit() !== null && (await setLimit(app, name, limit()!))) start();
    },
  };
}

export type Edit = ReturnType<typeof createEdit>;

const PERIODS: { value: Quota["period"]; label: string }[] = [
  { value: "day", label: "a day" },
  { value: "month", label: "a month" },
];

export default function LimitEditor(props: { edit: Edit }) {
  const { app, draft, change, wrong, changed } = props.edit;
  const capNote = createUniqueId();
  const amountNote = createUniqueId();
  const gate = () => gateFor(app, false);
  // What the plate's move began with.
  let before = draft();
  const says = () => {
    const { hold, cap } = draft();
    if (hold === "block") return "Blocked";
    return hold === "none" ? "No limit" : cap === null ? "Upload cap" : `Uploads capped at ${capText(cap, rateUnit())}`;
  };
  const rule = () => limitOf(limits(), app);
  const used = () => {
    const quota = rule()?.quota;
    return quota ? `${formatBytes(rule()?.used ?? 0)} used so far ${quota.period === "day" ? "today" : "this month"}.` : null;
  };

  return (
    <>
      <div class="limit">
        <TallGate
          depth={plateOf(draft())}
          held={draft().hold !== "none"}
          pending={changed() || !gate().held}
          marks={marksFor(rateUnit())}
          says={says()}
          onTake={() => (before = draft())}
          onPull={(depth) => change((d) => settle(pull(d, depth, rateUnit()), before))}
          onStep={(n) => change((d) => settle(step(d, n, rateUnit()), before))}
        />
        <div class="limit__cap">
          <label class="field">
            <span class="field__what">Upload cap</span>
            <input
              class="field__in"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              value={draft().capText}
              aria-invalid={wrong().cap !== null}
              aria-describedby={capNote}
              onInput={(e) => change((d) => typeCap(d, e.currentTarget.value, rateUnit()))}
            />
            <span>{rateUnit() === "bytes" ? "MB/s" : "Mbps"}</span>
          </label>
          <p class="note" id={capNote} aria-live="polite">
            {wrong().cap ?? "A cap slows uploads only. A block stops everything."}
          </p>
        </div>
      </div>
      <Show when={draft().hold !== "none"}>
        <Group title="When it applies">
          <Choice
            name="limit-when"
            label="When it applies"
            options={[
              { value: "always", label: "Always" },
              { value: "times", label: "At certain times" },
            ]}
            value={draft().timed ? "times" : "always"}
            onPick={(when) => change((d) => ({ ...d, timed: when === "times" }))}
          />
          <Show when={draft().timed}>
            <div class="times">
              <Time what="From" value={draft().from} onPick={(from) => change((d) => ({ ...d, from }))} />
              <Time what="to" value={draft().to} onPick={(to) => change((d) => ({ ...d, to }))} />
            </div>
            <div class="days" role="group" aria-label="Days it starts on">
              <For each={DAYS}>
                {(day, i) => (
                  <label class="day">
                    <input
                      type="checkbox"
                      class="unseen"
                      aria-label={FULL_DAYS[i()]}
                      checked={(draft().days & (1 << i())) !== 0}
                      onChange={() => change((d) => ({ ...d, days: d.days ^ (1 << i()) }))}
                    />
                    <span class="day__face" aria-hidden="true">{day}</span>
                  </label>
                )}
              </For>
            </div>
            <Show when={wrong().times ?? (overnight(draft()) ? "It ends on the next day." : null)}>
              {(note) => <p class="note" role="status">{note()}</p>}
            </Show>
          </Show>
        </Group>
        <Group title="How much first">
          <Choice
            name="limit-after"
            label="How much first"
            options={[
              { value: "start", label: "From the start" },
              { value: "amount", label: "After an amount" },
            ]}
            value={draft().metered ? "amount" : "start"}
            onPick={(after) => change((d) => ({ ...d, metered: after === "amount" }))}
          />
          <Show when={draft().metered}>
            <div class="amount">
              <label class="field">
                <span class="unseen">Amount</span>
                <input
                  class="field__in"
                  type="text"
                  inputmode="decimal"
                  autocomplete="off"
                  value={draft().amount}
                  aria-invalid={wrong().amount !== null}
                  aria-describedby={amountNote}
                  onInput={(e) => change((d) => ({ ...d, amount: e.currentTarget.value }))}
                />
                <span>GB</span>
              </label>
              <Choice name="limit-period" label="Counted for" options={PERIODS} value={draft().period} onPick={(period) => change((d) => ({ ...d, period }))} />
            </div>
            <p class="note" id={amountNote} aria-live="polite">
              {wrong().amount ?? [used(), "Internet traffic counts, in both directions."].filter(Boolean).join(" ")}
            </p>
          </Show>
        </Group>
      </Show>
    </>
  );
}

function Group(props: { title: string; children: JSX.Element }) {
  return (
    <div class="limit__group">
      <h4 class="limit__what">{props.title}</h4>
      {props.children}
    </div>
  );
}

function Time(props: { what: string; value: string; onPick: (value: string) => void }) {
  let field!: HTMLInputElement;
  // A time that is half typed reads as empty. Writing that back would clear the other half.
  createEffect(() => {
    if (field.value !== props.value) field.value = props.value;
  });
  return (
    <label class="times__one">
      {props.what}
      <input class="field__in" type="time" ref={field} onInput={(e) => props.onPick(e.currentTarget.value)} />
    </label>
  );
}
