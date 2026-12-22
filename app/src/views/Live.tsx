import type { JSX } from "solid-js";
import { backdropClose } from "../backdrop";
import { createMemo, createSignal, For, Index, onCleanup, onMount, Show } from "solid-js";
import { planNote, planOutlook } from "../plan";
import { planStale, planStatus, readPlanStatus } from "../planStore";
import ActivityChart from "../ActivityChart";
import AlertList from "../AlertList";
import { alerts, clearAlerts, setAlertsOpen } from "../alertsStore";
import BlockSwitch from "../BlockSwitch";
import CapChip from "../CapChip";
import { filterApps } from "../filter";
import { formatBytes, formatRate } from "../format";
import { rateUnit } from "../rateUnitStore";
import { monthQuery, monthStartLabel, rangeLabel, rangeQuery, replySeries, totals, type RangeId } from "../historyData";
import { CloseIcon, ConnectionsIcon, DataIcon, DownIcon, ExpandIcon, UpIcon } from "../icons";
import { limitsNote } from "../limits";
import { limits } from "../limitsStore";
import { avatarLetter, connectionsCard, peakLine, topApps } from "../live";
import Loading from "../Loading";
import RangeButtons from "../RangeButtons";
import { createSteadyRows } from "../steadyRows";
import { EMPTY_SERIES, type Series } from "../store";
import type { AppStat, Snapshot } from "../types";
import { createHistory } from "../useHistory";

const TOP_N = 5;
/** Alerts shown on the card; the dialog has the rest. */
const ALERTS_N = 3;

type ChartRange = "live" | Extract<RangeId, "1h" | "24h" | "7d">;

const CHART_RANGES: { id: ChartRange; label: string }[] = [
  { id: "live", label: "Live" },
  { id: "1h", label: rangeLabel("1h") },
  { id: "24h", label: rangeLabel("24h") },
  { id: "7d", label: rangeLabel("7d") },
];

const CONNECTIONS_HINT =
  "Open TCP connections and UDP flows with traffic in the last 30 seconds. Listening sockets are not counted.";

interface Props {
  snap: Snapshot;
  series: Series;
  query: string;
  connected: boolean;
  /** False in a plain browser, where history is made up too. */
  inTauri: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  onSeeAll: () => void;
  onOpenConnections: () => void;
}

/** "48.2 Mbps" -> the number and its unit, set apart. */
function split(text: string): [string, string] {
  const i = text.indexOf(" ");
  return [text.slice(0, i), text.slice(i + 1)];
}

function StatBody(props: { icon: JSX.Element; tone: string; label: string; value: string; unit?: string; note: string; extra?: string }) {
  return (
    <>
      <div class="stat__head">
        <span class={`chip-icon chip-icon--${props.tone}`}>{props.icon}</span>
        {props.label}
      </div>
      <div class="stat__value">
        <span class="stat__num">{props.value}</span>
        <Show when={props.unit}>
          <span class="stat__unit">{props.unit}</span>
        </Show>
      </div>
      <div class="stat__note">{props.note}</div>
      <Show when={props.extra}>
        <div class="stat__note">{props.extra}</div>
      </Show>
    </>
  );
}

function Stat(props: { icon: JSX.Element; tone: string; label: string; value: string; unit?: string; note: string; extra?: string }) {
  return (
    <div class="stat card">
      <StatBody {...props} />
    </div>
  );
}

function Legend() {
  return (
    <div class="legend">
      <span class="legend__item"><span class="legend__down" />Download</span>
      <span class="legend__item"><span class="legend__up" />Upload</span>
    </div>
  );
}

/** The chart, or a line saying why there is nothing to draw. */
function ChartOrNote(props: {
  chart: { series: Series; window?: [number, number]; note: string | null; loading?: boolean; stale?: boolean };
}) {
  return (
    <Show
      when={props.chart.note === null && !props.chart.loading}
      fallback={
        <div class="chart-note">
          <Show when={props.chart.loading} fallback={<p class="panel__empty">{props.chart.note}</p>}>
            <Loading label="Reading history" />
          </Show>
        </div>
      }
    >
      <ActivityChart series={props.chart.series} window={props.chart.window} stale={props.chart.stale} />
    </Show>
  );
}

export default function Live(props: Props) {
  const total = (pick: (a: AppStat) => number) => props.snap.apps.reduce((n, a) => n + pick(a), 0);
  const down = () => split(formatRate(total((a) => a.rate.down_bps), rateUnit()));
  const up = () => split(formatRate(total((a) => a.rate.up_bps), rateUnit()));
  const conn = () => connectionsCard(props.snap.connections, props.connected);
  const session = () => props.snap.session_total;
  const data = () => split(formatBytes(session().down + session().up));

  // The 1 h, 24 h and 7 d ranges read history; Live follows the snapshots.
  const [range, setRange] = createSignal<ChartRange>("live");
  const past = createHistory(() => {
    const id = range();
    return id === "live" ? null : { key: id, build: (now) => rangeQuery(id, now) };
  }, props.inTauri);
  const chart = createMemo((): { series: Series; window?: [number, number]; note: string | null; loading?: boolean; stale?: boolean } => {
    const id = range();
    if (id === "live") return { series: props.series, note: null };
    const reply = past.data();
    if (!reply || reply.buckets.length === 0) {
      return past.failed()
        ? { series: EMPTY_SERIES, note: "History is not available." }
        : { series: EMPTY_SERIES, note: null, loading: true };
    }
    // The reply brings its own bucket: while the next range loads, the old one stays up.
    const bucket = past.bucket();
    const series = replySeries(reply, bucket);
    return { series, window: [series.t[0], series.t[series.t.length - 1] + bucket], note: null, stale: !past.fresh() };
  });

  // Used this month: local days from the 1st to today.
  const month = createHistory(() => ({ key: "month", build: monthQuery }), props.inTauri);
  const monthTotal = createMemo(() => {
    const reply = month.data();
    return reply ? totals(reply) : null;
  });
  // With a data plan the card counts its cycle instead of the calendar month.
  onMount(() => {
    void readPlanStatus(props.inTauri);
    const timer = setInterval(() => void readPlanStatus(props.inTauri), 30_000);
    onCleanup(() => clearInterval(timer));
  });
  const steady = createSteadyRows(
    () => filterApps(props.snap.apps, props.query),
    () => props.query,
  );
  const top = createMemo(() => topApps(steady.rows(), TOP_N));
  // Blank rows that keep the Top apps card TOP_N rows tall.
  const blanks = createMemo(() => Array.from({ length: TOP_N - top().length }));

  const emptyText = () => {
    const q = props.query.trim();
    if (q !== "") return `No apps match “${q}”`;
    return props.connected
      ? "No app has used the network in the last 10 seconds."
      : "Per-app speeds show here once the Sluice service is running.";
  };

  let dialog!: HTMLDialogElement;
  const backdrop = backdropClose(() => dialog.close());
  let expandBtn!: HTMLButtonElement;
  // The dialog's chart lives only while it is open.
  const [open, setOpen] = createSignal(false);
  const openDialog = () => {
    // Open first so the chart is built at the dialog's real size, not 1x1.
    dialog.showModal();
    setOpen(true);
  };

  return (
    <>
      <section class="stats" aria-label="Summary">
        <Stat
          icon={<DownIcon size={24} />}
          tone="down"
          label="Download"
          value={down()[0]}
          unit={down()[1]}
          note={peakLine(props.snap.peak_today.down, rateUnit())}
        />
        <Stat
          icon={<UpIcon size={24} />}
          tone="up"
          label="Upload"
          value={up()[0]}
          unit={up()[1]}
          note={peakLine(props.snap.peak_today.up, rateUnit())}
        />
        <button
          type="button"
          class="stat card stat--action"
          title={CONNECTIONS_HINT}
          aria-label={`Active connections: ${conn().value === "—" ? "none" : conn().value}, ${conn().note}. ${CONNECTIONS_HINT} Opens the Connections screen.`}
          onClick={props.onOpenConnections}
        >
          <StatBody
            icon={<ConnectionsIcon size={24} />}
            tone="primary"
            label="Active connections"
            value={conn().value}
            note={conn().note}
          />
        </button>
        <Show
          when={planStatus()}
          fallback={
            <Show
              when={monthTotal()}
              fallback={
                <Stat
                  icon={<DataIcon size={24} />}
                  tone="primary"
                  label="Since sluiced started"
                  value={data()[0]}
                  unit={data()[1]}
                  note={`↓ ${formatBytes(session().down)} · ↑ ${formatBytes(session().up)}`}
                />
              }
            >
              {(m) => (
                <Stat
                  icon={<DataIcon size={24} />}
                  tone="primary"
                  label="Used this month"
                  value={split(formatBytes(m().down + m().up))[0]}
                  unit={split(formatBytes(m().down + m().up))[1]}
                  note={`↓ ${formatBytes(m().down)} · ↑ ${formatBytes(m().up)} · since ${monthStartLabel(new Date())}`}
                />
              )}
            </Show>
          }
        >
          {(p) => (
            <Stat
              icon={<DataIcon size={24} />}
              tone="primary"
              label="Used this cycle"
              value={split(formatBytes(p().up + p().down))[0]}
              unit={split(formatBytes(p().up + p().down))[1]}
              note={planNote(p())}
              extra={planStale() ? "Not updated. The service is not answering." : planOutlook(p())}
            />
          )}
        </Show>
      </section>

      <section class="live-row">
        <div class="card panel chart-card">
          <div class="panel__head">
            <h2 class="panel__title">Network activity</h2>
            <Legend />
            <RangeButtons ranges={CHART_RANGES} value={range()} onChange={setRange} label="Time range" />
            <button
              type="button"
              class="icon-btn icon-btn--small"
              ref={expandBtn}
              aria-label="Expand chart"
              aria-haspopup="dialog"
              onClick={openDialog}
            >
              <ExpandIcon size={20} />
            </button>
          </div>
          <ChartOrNote chart={chart()} />
        </div>

        <div class="card panel">
          <div class="panel__head">
            <h2 class="panel__title">Top apps</h2>
            <Show when={limitsNote(limits())}>{(note) => <span class="panel__note">{note()}</span>}</Show>
            <button type="button" class="text-btn" onClick={props.onSeeAll}>See all apps</button>
          </div>
          <div class="top-apps-wrap">
            <table class="top-apps">
              <colgroup>
                <col />
                <col class="col-num" />
                <col class="col-num" />
                <col class="col-cap" />
                <col class="col-switch" />
              </colgroup>
              <thead>
                <tr>
                  <th>App</th>
                  <th class="num">↓ Down</th>
                  <th class="num">↑ Up</th>
                  <th class="num">Upload cap</th>
                  <th class="num">Block</th>
                </tr>
              </thead>
              <tbody {...steady.handlers}>
                <Index each={top()}>
                  {(a) => (
                    <tr>
                      <td>
                        <div class="top-apps__app">
                          <span class="avatar" aria-hidden="true">
                            <Show when={props.icons.get(a().app)} fallback={avatarLetter(a().name)}>
                              {(url) => <img src={url()} width={24} height={24} alt="" />}
                            </Show>
                          </span>
                          <span class="top-apps__name" title={a().app}>{a().name}</span>
                        </div>
                      </td>
                      <td class="num down">{formatRate(a().rate.down_bps, rateUnit())}</td>
                      <td class="num up">{formatRate(a().rate.up_bps, rateUnit())}</td>
                      <td class="num">
                        <CapChip app={a().app} name={a().name} connected={props.connected} compact />
                      </td>
                      <td class="num">
                        <BlockSwitch app={a().app} name={a().name} connected={props.connected} compact />
                      </td>
                    </tr>
                  )}
                </Index>
                <For each={blanks()}>
                  {() => (
                    <tr class="top-apps__pad" aria-hidden="true">
                      <td><span class="top-apps__spacer" /></td>
                      <td class="num" />
                      <td class="num" />
                      <td />
                      <td />
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
            <Show when={top().length === 0}>
              <p class="panel__empty top-apps__overlay">{emptyText()}</p>
            </Show>
          </div>
        </div>
      </section>

      <section class="card panel" aria-labelledby="alerts-title">
        <div class="panel__head">
          <h2 id="alerts-title" class="panel__title">Recent alerts</h2>
          <Show when={alerts().length > ALERTS_N}>
            <button type="button" class="text-btn" onClick={() => setAlertsOpen(true)}>See all {alerts().length}</button>
          </Show>
          <Show when={alerts().length > 0}>
            <button type="button" class="text-btn" onClick={() => void clearAlerts()}>Clear all</button>
          </Show>
        </div>
        <Show when={alerts().length > 0} fallback={<p class="panel__empty">No alerts.</p>}>
          <AlertList alerts={alerts().slice(0, ALERTS_N)} />
        </Show>
      </section>

      <dialog
        class="chart-dialog"
        ref={dialog}
        aria-labelledby="chart-dialog-title"
        onClose={() => {
          setOpen(false);
          expandBtn.focus();
        }}
        {...backdrop}
      >
        <div class="chart-dialog__body">
          <div class="panel__head">
            <h2 class="panel__title" id="chart-dialog-title">Network activity</h2>
            <Legend />
            <button type="button" class="icon-btn icon-btn--small" aria-label="Close" onClick={() => dialog.close()}>
              <CloseIcon size={20} />
            </button>
          </div>
          <Show when={open()}>
            <ChartOrNote chart={chart()} />
          </Show>
        </div>
      </dialog>
    </>
  );
}
