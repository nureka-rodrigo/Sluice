// What hosts, traffic types or apps moved, the largest first: a name, an amount, and a bar in the
// colours of the two directions.
import { For, Show } from "solid-js";
import { formatBytes } from "./format";
import { barPct, downPct, largest, total, type UsageItem } from "./trafficData";
import type { ByteTotals } from "./types";

export default function Usage(props: { items: UsageItem[] }) {
  const most = () => largest(props.items);
  return (
    <ul class="rows">
      <For each={props.items}>
        {(item) => (
          <li class="rows__one">
            <span class="rows__name" title={item.name}>{item.name}</span>
            <Show when={item.sub}>
              <span class="rows__sub" classList={{ "rows__sub--warn": item.warn }}>{item.sub}</span>
            </Show>
            <span class="flow rows__when">{formatBytes(item.up + item.down)}</span>
            <UsageBar item={item} most={most()} />
          </li>
        )}
      </For>
    </ul>
  );
}

/** As long as its share of the largest, and split into download and upload. */
export function UsageBar(props: { item: ByteTotals; most: number }) {
  return (
    <span class="amountbar" style={{ width: `${barPct(props.item, props.most)}%` }} aria-hidden="true">
      <Show when={total(props.item) > 0}>
        <i class="amountbar__down" style={{ "flex-grow": downPct(props.item) }} />
        <i class="amountbar__up" style={{ "flex-grow": 100 - downPct(props.item) }} />
      </Show>
    </span>
  );
}
