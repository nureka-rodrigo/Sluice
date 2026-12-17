import { formatRate } from "../format";
import type { Snapshot } from "../types";

// Placeholder until the Live screen lands: just the current total rates.
export default function Live(props: { snap: Snapshot }) {
  const sum = (pick: (a: Snapshot["apps"][number]) => number) =>
    props.snap.apps.reduce((n, a) => n + pick(a), 0);
  return (
    <section class="card live-placeholder" aria-label="Total speed">
      <span class="down" title="Download">↓ {formatRate(sum((a) => a.rate.down_bps))}</span>
      <span class="up" title="Upload">↑ {formatRate(sum((a) => a.rate.up_bps))}</span>
    </section>
  );
}
