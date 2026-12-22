// The building blocks of the Settings screen. A card is one area (a title, an
// optional line under it, then rows). A row is one setting: its label and
// helper on the left, its control on the right, and an optional status line.
// The controls are native inputs styled as M3, so keyboard use comes for free.
import type { JSX } from "solid-js";
import { For, Show } from "solid-js";

/** One area of settings. `wide` spans the full row of the grid, otherwise cards pair up. */
export function SettingsCard(props: {
  id: string;
  title: string;
  icon: JSX.Element;
  description?: string;
  wide?: boolean;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <section
      class={`card settings-card${props.wide ? " settings-card--wide" : ""}${props.class ? ` ${props.class}` : ""}`}
      aria-labelledby={props.id}
    >
      <header class="settings-card__head">
        <span class="chip-icon" aria-hidden="true">{props.icon}</span>
        <div class="settings-card__heading">
          <h2 id={props.id} class="settings-card__title">{props.title}</h2>
          <Show when={props.description}>
            <p class="settings-card__description">{props.description}</p>
          </Show>
        </div>
      </header>
      {props.children}
    </section>
  );
}

/**
 * One setting. Give `labelFor` when the control is a single input, so the
 * label names it. Otherwise the label gets `labelId` for the control to point at.
 * `note` is a line under the helper, such as an error. It is a live region.
 */
export function SettingRow(props: {
  label: string;
  labelFor?: string;
  labelId?: string;
  helper?: JSX.Element;
  helperId?: string;
  note?: JSX.Element;
  noteTone?: "error";
  children?: JSX.Element;
}) {
  return (
    <div class="setting-row">
      <div class="setting-row__text">
        <Show
          when={props.labelFor}
          fallback={<span id={props.labelId} class="setting-row__label">{props.label}</span>}
        >
          <label id={props.labelId} for={props.labelFor} class="setting-row__label">{props.label}</label>
        </Show>
        <Show when={props.helper}>
          <span id={props.helperId} class="setting-row__helper">{props.helper}</span>
        </Show>
        <span
          class="setting-row__note"
          classList={{ "setting-row__note--error": props.noteTone === "error" }}
          role="status"
        >
          {props.note}
        </span>
      </div>
      <Show when={props.children}>
        <div class="setting-row__control">{props.children}</div>
      </Show>
    </div>
  );
}

/** An M3 switch over a native checkbox with role="switch". */
export function Switch(props: {
  id?: string;
  /** The accessible name, where no label element points at the switch. */
  label?: string;
  checked: boolean;
  disabled?: boolean;
  describedBy?: string;
  onChange: (on: boolean, input: HTMLInputElement) => void;
}) {
  return (
    <span class="switch-ctl">
      <input
        id={props.id}
        class="switch-ctl__input"
        type="checkbox"
        role="switch"
        checked={props.checked}
        disabled={props.disabled}
        aria-label={props.label}
        aria-describedby={props.describedBy}
        onChange={(e) => props.onChange(e.currentTarget.checked, e.currentTarget)}
      />
      <span class="switch-ctl__track" aria-hidden="true">
        <span class="switch-ctl__thumb" />
      </span>
    </span>
  );
}

/** M3 segmented buttons over native radios: arrow keys move the choice. */
export function Segmented<T extends string>(props: {
  name: string;
  labelledBy: string;
  options: { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <div class="segmented segmented--radio" role="radiogroup" aria-labelledby={props.labelledBy}>
      <For each={props.options}>
        {(o) => (
          <label class="segmented__btn">
            <input
              class="segmented__input"
              type="radio"
              name={props.name}
              value={o.value}
              checked={props.value === o.value}
              onChange={() => props.onChange(o.value)}
            />
            {o.label}
          </label>
        )}
      </For>
    </div>
  );
}
