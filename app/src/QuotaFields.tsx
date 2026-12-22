// How much an app may use before its block and cap apply.
import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import { formatQuota, quotaFromField } from "./schedule";
import type { Quota } from "./types";

const PERIODS = [
  { value: "day", label: "a day" },
  { value: "month", label: "a month" },
] as const;

/** What the fields start at for a limit that applies from the start. */
const FIRST: Quota = { bytes: 5e9, period: "day" };

interface Props {
  stored: Quota | null;
  disabled: boolean;
  /** Whether something here differs from what is saved. */
  onEdited: (edited: boolean) => void;
  onSave: (quota: Quota | null) => void;
}

export default function QuotaFields(props: Props) {
  // Read once: a later refresh must not overwrite what is being typed.
  const start = untrack(() => props.stored);
  const first = formatQuota((start ?? FIRST).bytes);
  const [after, setAfter] = createSignal(start !== null);
  const [field, setField] = createSignal(first);
  const [period, setPeriod] = createSignal((start ?? FIRST).period);
  const bytes = () => quotaFromField(field());
  const error = () => after() && bytes() === null;

  createEffect(() => {
    const edited =
      after() !== (start !== null) || (after() && (field() !== first || period() !== (start ?? FIRST).period));
    props.onEdited(edited);
  });

  const save = () => {
    if (error()) return;
    props.onSave(after() ? { bytes: bytes()!, period: period() } : null);
  };

  return (
    <fieldset class="schedule">
      <legend class="schedule__title">How much first</legend>
      <label class="schedule__choice">
        <input type="radio" name="after" checked={!after()} onChange={() => setAfter(false)} />
        From the start
      </label>
      <label class="schedule__choice">
        <input type="radio" name="after" checked={after()} onChange={() => setAfter(true)} />
        Only after it has used an amount
      </label>
      <Show when={after()}>
        <div class="schedule__days">
          <label class="cap-dialog__field">
            <input
              type="text"
              inputmode="decimal"
              autocomplete="off"
              aria-label="Amount in GB"
              aria-invalid={error()}
              value={untrack(field)}
              onInput={(e) => setField(e.currentTarget.value)}
            />
            <span>GB</span>
          </label>
          <For each={PERIODS}>
            {(p) => (
              <button type="button" class="chip cap__chip" aria-pressed={period() === p.value} onClick={() => setPeriod(p.value)}>
                {p.label}
              </button>
            )}
          </For>
        </div>
        <p class="cap-dialog__hint" aria-live="polite">
          {error()
            ? "Type an amount of at least 0.001 GB, with a full stop for decimals."
            : "Downloads and uploads on the internet, counted by this PC's calendar."}
        </p>
      </Show>
      <div class="cap-dialog__actions">
        <button type="button" class="btn btn--tonal" disabled={props.disabled || error()} onClick={save}>
          Save amount
        </button>
      </div>
    </fieldset>
  );
}
