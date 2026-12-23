import { Show } from "solid-js";
import { formatRate } from "./format";
import { rateUnit } from "./rateUnitStore";

/** A speed with the unit set smaller, and its direction as a colour and a word. */
export default function Rate(props: { bps: number; way?: "down" | "up" }) {
  const parts = () => formatRate(props.bps, rateUnit()).split(" ");
  return (
    <span class="rate flow">
      <Show when={props.way}>{(way) => <i class={`key key--${way()}`} />}</Show>
      <span class="rate__number">{parts()[0]}</span>{" "}
      <span class="rate__unit">
        {parts()[1]}
        <Show when={props.way}>{(way) => <span class="rate__way"> {way()}</span>}</Show>
      </span>
    </span>
  );
}
