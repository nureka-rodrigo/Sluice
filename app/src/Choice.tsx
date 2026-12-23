import { For } from "solid-js";

interface Props<T extends string> {
  /** Tells this set of radio buttons from the others on the page. */
  name: string;
  /** What is chosen here. Assistive technology says it, the page around it shows it. */
  label: string;
  options: { value: T; label: string }[];
  value: T;
  onPick: (value: T) => void;
}

/** One of a few, side by side. Radio buttons, so the arrow keys work. */
export default function Choice<T extends string>(props: Props<T>) {
  return (
    <div class="choice" role="radiogroup" aria-label={props.label}>
      <For each={props.options}>
        {(o) => (
          <label class="choice__one">
            <input
              type="radio"
              class="unseen"
              name={props.name}
              checked={props.value === o.value}
              onChange={() => props.onPick(o.value)}
            />
            <span class="choice__face">{o.label}</span>
          </label>
        )}
      </For>
    </div>
  );
}
