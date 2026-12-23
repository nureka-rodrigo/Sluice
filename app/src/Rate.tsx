import { Show } from "solid-js";
import { formatBytes, formatRate } from "./format";
import { rateUnit } from "./rateUnitStore";

type Way = "down" | "up";

/** A speed. */
export default function Rate(props: { bps: number; way?: Way }) {
  return <Figure text={formatRate(props.bps, rateUnit())} widest={rateUnit() === "bytes" ? "MB/s" : "Mbps"} way={props.way} />;
}

/** How much moved. */
export function Amount(props: { bytes: number; way?: Way }) {
  return <Figure text={formatBytes(props.bytes)} widest="MB" way={props.way} />;
}

/**
 * A number with its unit set smaller, and its direction as a colour and a word. Each part knows its
 * widest form, so that a list can leave room for it and nothing moves when the number changes.
 */
function Figure(props: { text: string; widest: string; way?: Way }) {
  const parts = () => props.text.split(" ");
  return (
    <span class="rate flow">
      <Show when={props.way}>{(way) => <i class={`key key--${way()}`} />}</Show>
      <span class="rate__number" data-widest="88.8">{parts()[0]}</span>{" "}
      <span class="rate__unit">
        <span data-widest={props.widest}>{parts()[1]}</span>
        <Show when={props.way}>{(way) => <>{" "}<span class="rate__way" data-widest="down">{way()}</span></>}</Show>
      </span>
    </span>
  );
}
