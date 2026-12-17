import type { JSX } from "solid-js";
import { createMemo, createSignal, For, Show } from "solid-js";
import ActivityChart from "../ActivityChart";
import { filterApps } from "../filter";
import { formatBytes, formatRate } from "../format";
import { CloseIcon, ConnectionsIcon, DataIcon, DownIcon, ExpandIcon, UpIcon } from "../icons";
import { avatarLetter, connectionsCard, peakLine, topApps } from "../live";
import type { Series } from "../store";
import type { AppStat, Snapshot } from "../types";

const TOP_N = 5;

const CONNECTIONS_HINT =
  "Open TCP connections and UDP flows with traffic in the last 30 seconds. Listening sockets are not counted.";

interface Props {
  snap: Snapshot;
  series: Series;
  query: string;
  connected: boolean;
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

function StatBody(props: { icon: JSX.Element; tone: string; label: string; value: string; unit?: string; note: string }) {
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
    </>
  );
}

function Stat(props: { icon: JSX.Element; tone: string; label: string; value: string; unit?: string; note: string }) {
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

export default function Live(props: Props) {
  const total = (pick: (a: AppStat) => number) => props.snap.apps.reduce((n, a) => n + pick(a), 0);
  const down = () => split(formatRate(total((a) => a.rate.down_bps)));
  const up = () => split(formatRate(total((a) => a.rate.up_bps)));
  const conn = () => connectionsCard(props.snap.connections, props.connected);
  const session = () => props.snap.session_total;
  const data = () => split(formatBytes(session().down + session().up));
  const top = createMemo(() => topApps(filterApps(props.snap.apps, props.query), TOP_N));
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
          note={peakLine(props.snap.peak_today.down)}
        />
        <Stat
          icon={<UpIcon size={24} />}
          tone="up"
          label="Upload"
          value={up()[0]}
          unit={up()[1]}
          note={peakLine(props.snap.peak_today.up)}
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
        <Stat
          icon={<DataIcon size={24} />}
          tone="primary"
          label="Since sluiced started"
          value={data()[0]}
          unit={data()[1]}
          note={`↓ ${formatBytes(session().down)} · ↑ ${formatBytes(session().up)}`}
        />
      </section>

      <section class="live-row">
        <div class="card panel chart-card">
          <div class="panel__head">
            <h2 class="panel__title">Network activity</h2>
            <Legend />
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
          <ActivityChart series={props.series} />
        </div>

        <div class="card panel">
          <div class="panel__head">
            <h2 class="panel__title">Top apps</h2>
            <button type="button" class="text-btn" onClick={props.onSeeAll}>See all apps</button>
          </div>
          <div class="top-apps-wrap">
            <table class="top-apps">
              <colgroup>
                <col />
                <col class="col-num" />
                <col class="col-num" />
              </colgroup>
              <thead>
                <tr>
                  <th>App</th>
                  <th class="num">↓ Down</th>
                  <th class="num">↑ Up</th>
                </tr>
              </thead>
              <tbody>
                <For each={top()}>
                  {(a) => (
                    <tr>
                      <td>
                        <div class="top-apps__app">
                          <span class="avatar" aria-hidden="true">
                            <Show when={props.icons.get(a.app)} fallback={avatarLetter(a.name)}>
                              {(url) => <img src={url()} width={24} height={24} alt="" />}
                            </Show>
                          </span>
                          <span class="top-apps__name" title={a.app}>{a.name}</span>
                        </div>
                      </td>
                      <td class="num down">{formatRate(a.rate.down_bps)}</td>
                      <td class="num up">{formatRate(a.rate.up_bps)}</td>
                    </tr>
                  )}
                </For>
                <For each={blanks()}>
                  {() => (
                    <tr class="top-apps__pad" aria-hidden="true">
                      <td><span class="top-apps__spacer" /></td>
                      <td class="num" />
                      <td class="num" />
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

      <dialog
        class="chart-dialog"
        ref={dialog}
        aria-labelledby="chart-dialog-title"
        onClose={() => {
          setOpen(false);
          expandBtn.focus();
        }}
        // The dialog has no padding, so a click on the dialog itself is a click on the backdrop.
        onClick={(e) => e.target === dialog && dialog.close()}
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
            <ActivityChart series={props.series} />
          </Show>
        </div>
      </dialog>
    </>
  );
}
