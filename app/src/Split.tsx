// A screen that is a list on the water, with what goes with it on the bank. Both scroll on their own.
import { Show, type JSX } from "solid-js";
import { covered } from "./place";
import type { SettingId } from "./settingList";

interface Props {
  title: string;
  /** Under the title. */
  under?: JSX.Element;
  /** The list goes on over the wall, as its rows have gates in it. */
  gates?: boolean;
  /** The list can be long, so the keyboard comes to the bank first. */
  long?: boolean;
  bank: JSX.Element;
  /** Under the bank, always in sight. */
  foot?: JSX.Element;
  onScroll?: (e: Event & { currentTarget: HTMLElement }) => void;
  children: JSX.Element;
}

export default function Split(props: Props) {
  const Sea = () => (
    <div class="split__sea">
      <header class="view__sea">
        <div class="view__words">
          <h1 class="view__title">{props.title || "\u00a0"}</h1>
          <Show when={"under" in props}>
            <div class="view__totals">{props.under}</div>
          </Show>
        </div>
      </header>
      <div class="split__body" classList={{ "split__body--gates": props.gates }} onScroll={(e) => props.onScroll?.(e)}>
        {props.children}
      </div>
    </div>
  );
  return (
    <div class="split">
      <Show when={!props.long}>
        <Sea />
      </Show>
      <div class="split__side">
        <div class="split__bank onland" inert={covered()}>
          {props.bank}
        </div>
        {props.foot}
      </div>
      <Show when={props.long}>
        <Sea />
      </Show>
    </div>
  );
}

/** One matter on the bank. */
export function Pane(props: { title?: string; setting?: SettingId; children: JSX.Element }) {
  return (
    <section class="pane" aria-label={props.title} data-setting={props.setting}>
      <Show when={props.title}>
        <h2 class="pane__title">{props.title}</h2>
      </Show>
      {props.children}
    </section>
  );
}
