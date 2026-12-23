import { Show } from "solid-js";
import { formatBytes, formatRate } from "./format";
import { rateUnit } from "./rateUnitStore";

type Way = "down" | "up";

/** A speed. */
export default function Rate(props: { bps: number; way?: Way }) {
  return <Figure text={formatRate(props.bps, rateUnit())} way={props.way} />;
}

/** How much moved. */
export function Amount(props: { bytes: number; way?: Way }) {
  return <Figure text={formatBytes(props.bytes)} way={props.way} />;
}

/** A number with its unit set smaller, and its direction as a colour and a word. */
function Figure(props: { text: string; way?: Way }) {
  const parts = () => props.text.split(" ");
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
