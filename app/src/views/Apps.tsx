import { Index, Show } from "solid-js";
import { formatBytes, formatRate } from "../format";
import BlockSwitch from "../BlockSwitch";
import CapChip from "../CapChip";
import { limits } from "../limitsStore";
import { rateUnit } from "../rateUnitStore";
import { createSteadyRows } from "../steadyRows";
import { sparklinePoints } from "../history";
import { AppsIcon } from "../icons";
import type { AppStat } from "../types";

const SPARK_W = 80;
const SPARK_H = 20;

interface Props {
  /** Apps to list, already filtered by the search query. */
  apps: AppStat[];
  query: string;
  connected: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  /** App id -> combined speed samples. */
  spark: Map<string, number[]>;
}

export default function Apps(props: Props) {
  const emptyText = () => {
    const q = props.query.trim();
    if (q !== "") return `No apps match “${q}”`;
    return props.connected
      ? "No app has used the network in the last 10 seconds."
      : "Per-app speeds show here once the Sluice service is running.";
  };

  const steady = createSteadyRows(
    () => props.apps,
    () => props.query,
  );

  return (
    <section class="card">
      <Show when={limits()?.problem}>{(problem) => <p class="apps-problem" role="status">{problem()}</p>}</Show>
      <Show when={limits()?.cap_problem}>{(problem) => <p class="apps-problem" role="status">{problem()}</p>}</Show>
      <table class="apps">
        <colgroup>
          <col />
          <col />
          <col class="col-num" />
          <col class="col-num" />
          <col class="col-num" />
          <col class="col-spark-width" />
          <col class="col-cap" />
          <col class="col-block" />
        </colgroup>
        <thead>
          <tr>
            <th class="col-icon"><span class="visually-hidden">Icon</span></th>
            <th>App</th>
            <th class="num">Download</th>
            <th class="num">Upload</th>
            <th class="num">Total</th>
            <th class="col-spark">Last 60 s</th>
            <th>Upload cap</th>
            <th>Block</th>
          </tr>
        </thead>
        <tbody {...steady.handlers}>
          <Index
            each={steady.rows()}
            fallback={
              <tr class="empty">
                <td colSpan={8}>{emptyText()}</td>
              </tr>
            }
          >
            {(a) => (
              <tr classList={{ idle: a().rate.up_bps + a().rate.down_bps === 0 }}>
                <td class="col-icon">
                  <Show when={props.icons.get(a().app)} fallback={<AppsIcon class="app-icon generic" size={20} />}>
                    {(url) => <img class="app-icon" src={url()} width={20} height={20} alt="" />}
                  </Show>
                </td>
                <td class="name" title={a().app}>{a().name}</td>
                <td class="num down">{formatRate(a().rate.down_bps, rateUnit())}</td>
                <td class="num up">{formatRate(a().rate.up_bps, rateUnit())}</td>
                <td class="num">{formatBytes(a().total.down + a().total.up)}</td>
                <td class="col-spark">
                  <svg
                    class="spark"
                    width={SPARK_W}
                    height={SPARK_H}
                    viewBox={`0 0 ${SPARK_W} ${SPARK_H}`}
                    aria-hidden="true"
                  >
                    <polyline points={sparklinePoints(props.spark.get(a().app) ?? [], SPARK_W, SPARK_H)} />
                  </svg>
                </td>
                <td class="col-cap">
                  <CapChip app={a().app} name={a().name} connected={props.connected} />
                </td>
                <td class="col-block">
                  <BlockSwitch app={a().app} name={a().name} connected={props.connected} />
                </td>
              </tr>
            )}
          </Index>
        </tbody>
      </table>
    </section>
  );
}
