import { For } from "solid-js";

/** M3 segmented buttons for choosing one of a few time ranges. */
export default function RangeButtons<T extends string>(props: {
  ranges: { id: T; label: string }[];
  value: T;
  onChange: (id: T) => void;
  label: string;
}) {
  return (
    <div class="segmented" role="group" aria-label={props.label}>
      <For each={props.ranges}>
        {(r) => (
          <button
            type="button"
            class="segmented__btn"
            aria-pressed={props.value === r.id}
            onClick={() => props.onChange(r.id)}
          >
            {r.label}
          </button>
        )}
      </For>
    </div>
  );
}
