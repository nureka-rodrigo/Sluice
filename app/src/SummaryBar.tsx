import { Show } from "solid-js";
import { formatBytes } from "./format";
import { barPct, downPct, scopeBars, total } from "./trafficData";
import type { ByteTotals, ScopeTotals } from "./types";

interface Props {
  down: number;
  up: number;
  scopes: ScopeTotals;
  /** The scope being filtered on, if any. */
  scope: "internet" | "local" | null;
  /** A scope bar was pressed. */
  onScope: (scope: "internet" | "local") => void;
}

function ScopeBar(props: { label: string; value: ByteTotals; max: number; pressed: boolean; onPress: () => void }) {
  return (
    <button type="button" class="scope" aria-pressed={props.pressed} title="Click to filter by this" onClick={props.onPress}>
      <span class="scope__label">{props.label}</span>
      <span class="scope__track" aria-hidden="true">
        <span class="usage__fill" style={{ width: `${barPct(props.value, props.max)}%` }}>
          <span class="usage__down" style={{ width: `${downPct(props.value)}%` }} />
          <span class="usage__up" />
        </span>
      </span>
      <span class="scope__bytes" title={`↓ ${formatBytes(props.value.down)} · ↑ ${formatBytes(props.value.up)}`}>
        {formatBytes(total(props.value))}
      </span>
    </button>
  );
}

/** The totals for the window, and how much went to the internet and how much stayed on the local network. */
export default function SummaryBar(props: Props) {
  const bars = () => scopeBars(props.scopes);
  return (
    <section class="card traffic-summary" aria-label="Totals for this range">
      <dl class="traffic-summary__totals">
        <div>
          <dt>Download</dt>
          <dd class="down">↓ {formatBytes(props.down)}</dd>
        </div>
        <div>
          <dt>Upload</dt>
          <dd class="up">↑ {formatBytes(props.up)}</dd>
        </div>
        <div>
          <dt>Total</dt>
          <dd>{formatBytes(props.down + props.up)}</dd>
        </div>
      </dl>
      <div class="traffic-summary__scopes">
        <ScopeBar
          label="Internet"
          value={bars().internet}
          max={bars().max}
          pressed={props.scope === "internet"}
          onPress={() => props.onScope("internet")}
        />
        <ScopeBar
          label="Local network"
          value={bars().local}
          max={bars().max}
          pressed={props.scope === "local"}
          onPress={() => props.onScope("local")}
        />
        <Show when={total(props.scopes.unclassified) > 0}>
          <p class="scope__note" title="Bytes that no connection could be matched to">
            Not classified: {formatBytes(total(props.scopes.unclassified))}
          </p>
        </Show>
      </div>
    </section>
  );
}
