// A screen that is a list on the water, with what goes with it on the bank. Both scroll on their own.
import { type JSX } from "solid-js";
import { covered } from "./place";

interface Props {
  title: string;
  /** Under the title. */
  under?: JSX.Element;
  /** The list goes on over the wall, as its rows have gates in it. */
  gates?: boolean;
  bank: JSX.Element;
  /** Under the bank, always in sight. */
  foot?: JSX.Element;
  onScroll?: (e: Event & { currentTarget: HTMLElement }) => void;
  children: JSX.Element;
}

export default function Split(props: Props) {
  return (
    <div class="split">
      <div class="split__sea">
        <header class="view__sea">
          <div class="view__words">
            <h1 class="view__title">{props.title || "\u00a0"}</h1>
            <div class="view__totals">{props.under}</div>
          </div>
        </header>
        <div class="split__body" classList={{ "split__body--gates": props.gates }} onScroll={(e) => props.onScroll?.(e)}>
          {props.children}
        </div>
      </div>
      <div class="split__side">
        <div class="split__bank onland" inert={covered()}>
          {props.bank}
        </div>
        {props.foot}
      </div>
    </div>
  );
}

/** One matter on the bank. */
export function Pane(props: { title?: string; side?: JSX.Element; children: JSX.Element }) {
  return (
    <section class="pane" aria-label={props.title}>
      {props.title && (
        <div class="pane__head">
          <h2 class="pane__title">{props.title}</h2>
          {props.side}
        </div>
      )}
      {props.children}
    </section>
  );
}
