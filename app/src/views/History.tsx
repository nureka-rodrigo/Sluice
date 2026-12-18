import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import ActivityChart from "../ActivityChart";
import { formatBytes } from "../format";
import { appsCsv, bucketsCsv, exportName, rangeLabel, rangeQuery, replySeries, totals, type RangeId } from "../historyData";
import { saveExport } from "../historyApi";
import { AppsIcon, CloseIcon } from "../icons";
import Loading from "../Loading";
import RangeButtons from "../RangeButtons";
import type { HistoryApp } from "../types";
import { createHistory } from "../useHistory";

type HistoryRange = Exclude<RangeId, "1h">;

const RANGES: { id: HistoryRange; label: string }[] = (["24h", "7d", "30d", "1y"] as const).map((id) => ({
  id,
  label: rangeLabel(id),
}));

interface Props {
  /** The top-bar search: narrows the app list. */
  query: string;
  connected: boolean;
  inTauri: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  /** Called with the apps being listed, so the shell can fetch their icons. */
  onApps: (apps: { app: string }[]) => void;
}

/** Past usage: a chart for a range, who used it, and CSV export. */
export default function History(props: Props) {
  const [range, setRange] = createSignal<HistoryRange>("7d");
  // The app the chart is narrowed to; null shows every app.
  const [selected, setSelected] = createSignal<string | null>(null);
  const [saved, setSaved] = createSignal<string | null>(null);

  const history = createHistory(() => {
    const id = range();
    const app = selected();
    return { key: id, build: (now) => rangeQuery(id, now, app) };
  }, props.inTauri);

  // The reply brings its own bucket: while the next range loads, the old one stays up.
  const chart = createMemo(() => {
    const reply = history.data();
    if (!reply || reply.buckets.length === 0) return null;
    const bucket = history.bucket();
    const series = replySeries(reply, bucket);
    return { series, window: [series.t[0], series.t[series.t.length - 1] + bucket] as [number, number] };
  });
  const sum = createMemo(() => {
    const reply = history.data();
    return reply ? totals(reply) : { up: 0, down: 0 };
  });
  const apps = createMemo(() => {
    const q = props.query.trim().toLowerCase();
    const all = history.data()?.apps ?? [];
    return q === "" ? all : all.filter((a) => a.name.toLowerCase().includes(q) || a.app.toLowerCase().includes(q));
  });
  const grand = createMemo(() => (history.data()?.apps ?? []).reduce((n, a) => n + a.up + a.down, 0));
  const selectedName = () => {
    const path = selected();
    return path === null ? null : (history.data()?.apps.find((a) => a.app === path)?.name ?? path);
  };

  createEffect(() => props.onApps(apps().filter((a) => a.app !== "")));

  const unavailable = () => history.failed() || !props.connected;
  const loading = () => !unavailable() && history.data() === null;
  const emptyText = () => {
    if (unavailable()) return "History is not available. It shows here once the Sluice service is running.";
    const q = props.query.trim();
    return q === "" ? "No usage recorded in this range yet." : `No apps match “${q}”`;
  };

  const pickRange = (id: HistoryRange) => {
    setSaved(null);
    setRange(id);
  };

  const save = async (what: "usage" | "apps") => {
    const reply = history.data();
    if (!reply || !history.fresh()) return;
    const text = what === "usage" ? bucketsCsv(reply, history.bucket()) : appsCsv(reply);
    try {
      const where = await saveExport(exportName(what, range(), new Date()), text, props.inTauri);
      setSaved(`Saved to ${where}`);
    } catch (e) {
      setSaved(`Could not save: ${typeof e === "string" ? e : "unknown error"}`);
    }
  };

  /** The spinner while history is being read, else the reason there is nothing to show. */
  const emptyContent = () => (loading() ? <Loading label="Reading history" /> : emptyText());

  const share = (a: HistoryApp) => (grand() > 0 ? ((a.up + a.down) / grand()) * 100 : 0);

  return (
    <>
      <section class="card panel history-chart">
        <div class="panel__head">
          <h2 class="panel__title">
            Network usage
            <Show when={selectedName()}>{(name) => <span class="panel__sub"> · {name()}</span>}</Show>
          </h2>
          <div class="legend">
            <span class="legend__item"><span class="legend__down" />Download</span>
            <span class="legend__item"><span class="legend__up" />Upload</span>
          </div>
          <RangeButtons ranges={RANGES} value={range()} onChange={pickRange} label="Time range" />
        </div>
        <div class="history-totals">
          <span class="down">↓ {formatBytes(sum().down)}</span>
          <span class="up">↑ {formatBytes(sum().up)}</span>
          <Show when={selected() !== null}>
            <button type="button" class="filter-chip" aria-pressed="true" onClick={() => setSelected(null)}>
              {selectedName()}
              <CloseIcon size={16} />
              <span class="visually-hidden">Show every app</span>
            </button>
          </Show>
        </div>
        <Show
          when={chart()}
          fallback={
            <div class="chart-note">
              <Show when={loading()} fallback={<p class="panel__empty">{emptyText()}</p>}>
                <Loading label="Reading history" />
              </Show>
            </div>
          }
        >
          {(c) => <ActivityChart series={c().series} window={c().window} stale={!history.fresh()} />}
        </Show>
      </section>

      <section class="card">
        <div class="history-list-head">
          <h2 class="panel__title">Apps</h2>
          <button type="button" class="text-btn" disabled={!history.fresh()} onClick={() => save("usage")}>
            Export chart (CSV)
          </button>
          <button type="button" class="text-btn" disabled={!history.fresh()} onClick={() => save("apps")}>
            Export apps (CSV)
          </button>
        </div>
        <Show when={saved()}>
          {(text) => <p class="history-saved" role="status">{text()}</p>}
        </Show>
        <table class="apps history-apps">
          <colgroup>
            <col />
            <col />
            <col class="col-share" />
            <col class="col-num" />
            <col class="col-num" />
            <col class="col-num" />
          </colgroup>
          <thead>
            <tr>
              <th class="col-icon"><span class="visually-hidden">Icon</span></th>
              <th>App</th>
              <th class="col-share">Share</th>
              <th class="num">Download</th>
              <th class="num">Upload</th>
              <th class="num">Total</th>
            </tr>
          </thead>
          <tbody>
            <For
              each={apps()}
              fallback={
                <tr class="empty">
                  <td colSpan={6}>{emptyContent()}</td>
                </tr>
              }
            >
              {(a) => (
                <tr classList={{ selected: a.app !== "" && a.app === selected() }}>
                  <td class="col-icon">
                    <Show when={props.icons.get(a.app)} fallback={<AppsIcon class="app-icon generic" size={20} />}>
                      {(url) => <img class="app-icon" src={url()} width={20} height={20} alt="" />}
                    </Show>
                  </td>
                  <td class="name" title={a.app}>
                    <Show when={a.app !== ""} fallback={a.name}>
                      <button
                        type="button"
                        class="row-btn"
                        aria-pressed={a.app === selected()}
                        title={`Show only ${a.name} in the chart`}
                        onClick={() => setSelected(a.app === selected() ? null : a.app)}
                      >
                        {a.name}
                      </button>
                    </Show>
                  </td>
                  <td class="col-share">
                    <span class="share" title={`${share(a).toFixed(1)}% of the total`}>
                      <span class="share__fill" style={{ width: `${share(a)}%` }} />
                    </span>
                  </td>
                  <td class="num down">{formatBytes(a.down)}</td>
                  <td class="num up">{formatBytes(a.up)}</td>
                  <td class="num">{formatBytes(a.down + a.up)}</td>
                </tr>
              )}
            </For>
          </tbody>
        </table>
      </section>
    </>
  );
}
