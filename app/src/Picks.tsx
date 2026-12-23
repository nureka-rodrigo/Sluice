import { createUniqueId, Index, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import type { GlobeIcon } from "./icons";
import { iconsOnly } from "./place";

interface Props<T extends string> {
  /** Tells this set of radio buttons from the others on the page. */
  name: string;
  label: string;
  options: { value: T; label: string; icon: typeof GlobeIcon; count: number }[];
  value: T;
  onPick: (value: T) => void;
}

/** One of a few, one below the other, each with how many it leaves on show. On a folded bank the icons do. */
export default function Picks<T extends string>(props: Props<T>) {
  const id = createUniqueId();
  return (
    <div class="picks" role="radiogroup" aria-labelledby={id}>
      <span class="picks__label" id={id}>{props.label}</span>
      {/* By position: a new count must not make a new button under the keyboard. */}
      <Index each={props.options}>
        {(o) => (
          <label class="picks__one" classList={{ "picks__one--none": o().count === 0 }} title={iconsOnly() ? o().label : undefined}>
            <input type="radio" class="unseen" name={props.name} checked={props.value === o().value} onChange={() => props.onPick(o().value)} />
            <span class="picks__icon">
              <Dynamic component={o().icon} size={18} />
            </span>
            <span class="picks__name">{o().label}</span>
            <Show when={o().count > 0}>
              <span class="flow picks__count">{o().count.toLocaleString("en-US")}</span>
            </Show>
          </label>
        )}
      </Index>
    </div>
  );
}
