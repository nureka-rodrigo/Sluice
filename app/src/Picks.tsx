import { createUniqueId, For, Show } from "solid-js";

interface Props<T extends string> {
  /** Tells this set of radio buttons from the others on the page. */
  name: string;
  label: string;
  options: { value: T; label: string; count: number }[];
  value: T;
  onPick: (value: T) => void;
}

/** One of a few, one below the other, each with how many it leaves on show. */
export default function Picks<T extends string>(props: Props<T>) {
  const id = createUniqueId();
  return (
    <div class="picks" role="radiogroup" aria-labelledby={id}>
      <span class="picks__label" id={id}>{props.label}</span>
      <For each={props.options}>
        {(o) => (
          <label class="picks__one" classList={{ "picks__one--none": o.count === 0 }}>
            <input type="radio" class="unseen" name={props.name} checked={props.value === o.value} onChange={() => props.onPick(o.value)} />
            <span class="picks__name">{o.label}</span>
            <Show when={o.count > 0}>
              <span class="flow picks__count">{o.count.toLocaleString("en-US")}</span>
            </Show>
          </label>
        )}
      </For>
    </div>
  );
}
