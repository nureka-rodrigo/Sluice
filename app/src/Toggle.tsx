// A setting that is on or off, with what it does beside it.
import { createUniqueId, Show, type JSX } from "solid-js";

interface Props {
  label: string;
  /** Said by assistive technology only, where the words around it say the same. */
  quiet?: boolean;
  note?: JSX.Element;
  /** What went wrong, or stands in the way. */
  trouble?: string | null;
  checked: boolean;
  disabled?: boolean;
  /** The switch follows `checked`, so it moves once the change has really happened. */
  onChange: (on: boolean) => void;
}

export default function Toggle(props: Props) {
  const id = createUniqueId();
  const note = createUniqueId();
  return (
    <div class="toggle" classList={{ "toggle--off": props.disabled }}>
      <label class="toggle__name" classList={{ unseen: props.quiet }} for={id}>{props.label}</label>
      <span class="toggle__switch">
        <input
          id={id}
          class="toggle__input"
          type="checkbox"
          role="switch"
          checked={props.checked}
          disabled={props.disabled}
          aria-describedby={props.note || props.trouble ? note : undefined}
          onChange={(e) => {
            const on = e.currentTarget.checked;
            e.currentTarget.checked = props.checked;
            props.onChange(on);
          }}
        />
        <span class="toggle__track" aria-hidden="true" />
      </span>
      <div class="toggle__note" id={note}>
        {props.note}
        <Show when={props.trouble}>
          <p class="toggle__trouble" role="status">{props.trouble}</p>
        </Show>
      </div>
    </div>
  );
}
