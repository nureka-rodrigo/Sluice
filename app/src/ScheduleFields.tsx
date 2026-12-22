// When an app's block and cap are in force: always, or between two times on
// chosen days.
import { createEffect, createSignal, For, Show, untrack } from "solid-js";
import { DAYS, fromClock, scheduleError, toClock } from "./schedule";
import type { Schedule } from "./types";

/** What the fields start at for a limit that is always in force. */
const NIGHT: Schedule = { from: 22 * 60, to: 6 * 60, days: 127 };

interface Props {
  stored: Schedule | null;
  disabled: boolean;
  /** Whether something here differs from what is saved. */
  onEdited: (edited: boolean) => void;
  onSave: (schedule: Schedule | null) => void;
}

export default function ScheduleFields(props: Props) {
  // Read once: a later refresh must not overwrite what is being chosen.
  const start = untrack(() => props.stored);
  const [timed, setTimed] = createSignal(start !== null);
  const [from, setFrom] = createSignal(toClock((start ?? NIGHT).from));
  const [to, setTo] = createSignal(toClock((start ?? NIGHT).to));
  const [days, setDays] = createSignal((start ?? NIGHT).days);
  createEffect(() => {
    const was = start ?? NIGHT;
    const edited =
      timed() !== (start !== null) ||
      (timed() && (from() !== toClock(was.from) || to() !== toClock(was.to) || days() !== was.days));
    props.onEdited(edited);
  });
  const error = () => (timed() ? scheduleError(fromClock(from()), fromClock(to()), days()) : null);

  const save = () => {
    if (error()) return;
    props.onSave(timed() ? { from: fromClock(from())!, to: fromClock(to())!, days: days() } : null);
  };

  return (
    <fieldset class="schedule">
      <legend class="schedule__title">When it applies</legend>
      <label class="schedule__choice">
        <input type="radio" name="when" checked={!timed()} onChange={() => setTimed(false)} />
        Always
      </label>
      <label class="schedule__choice">
        <input type="radio" name="when" checked={timed()} onChange={() => setTimed(true)} />
        Only at certain times
      </label>
      <Show when={timed()}>
        <div class="schedule__times">
          <label>
            From <input type="time" value={untrack(from)} onInput={(e) => setFrom(e.currentTarget.value)} />
          </label>
          <label>
            To <input type="time" value={untrack(to)} onInput={(e) => setTo(e.currentTarget.value)} />
          </label>
        </div>
        <div class="schedule__days" role="group" aria-label="Days it starts on">
          <For each={DAYS}>
            {(day, i) => (
              <button
                type="button"
                class="chip cap__chip"
                aria-pressed={(days() & (1 << i())) !== 0}
                onClick={() => setDays((d) => d ^ (1 << i()))}
              >
                {day}
              </button>
            )}
          </For>
        </div>
        <p class="cap-dialog__hint" aria-live="polite">
          {error() ?? "Times are this PC's own. An end before the start is on the next day."}
        </p>
      </Show>
      <div class="cap-dialog__actions">
        <button type="button" class="btn btn--tonal" disabled={props.disabled || error() !== null} onClick={save}>
          Save times
        </button>
      </div>
    </fieldset>
  );
}
