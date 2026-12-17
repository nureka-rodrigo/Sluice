import { createSignal, For, onCleanup, onMount } from "solid-js";
import { demoSnapshot } from "./demo";
import { formatBytes, formatRate } from "./format";
import type { Snapshot } from "./types";

export default function App() {
  const [snap, setSnap] = createSignal<Snapshot>(demoSnapshot());

  onMount(() => {
    const id = setInterval(() => setSnap(demoSnapshot()), 1000);
    onCleanup(() => clearInterval(id));
  });

  const total = () =>
    snap().apps.reduce(
      (acc, a) => ({ up: acc.up + a.rate.up_bps, down: acc.down + a.rate.down_bps }),
      { up: 0, down: 0 },
    );

  return (
    <main class="shell">
      <header class="top">
        <h1>Sluice</h1>
        <span class="badge" title="The GUI is not connected to sluiced yet">demo data</span>
        <div class="totals">
          <span class="down">↓ {formatRate(total().down)}</span>
          <span class="up">↑ {formatRate(total().up)}</span>
        </div>
      </header>

      <table class="apps">
        <thead>
          <tr>
            <th>App</th>
            <th class="num">Download</th>
            <th class="num">Upload</th>
            <th class="num">Today</th>
          </tr>
        </thead>
        <tbody>
          <For each={snap().apps}>
            {(a) => (
              <tr>
                <td title={a.app}>{a.name}</td>
                <td class="num down">{formatRate(a.rate.down_bps)}</td>
                <td class="num up">{formatRate(a.rate.up_bps)}</td>
                <td class="num">{formatBytes(a.today.down + a.today.up)}</td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
    </main>
  );
}
