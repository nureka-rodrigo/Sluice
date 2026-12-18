import { createMemo, createSignal, Show } from "solid-js";
import ActivityChart from "../ActivityChart";
import { formatBytes } from "../format";
import {
  appsCsv,
  bucketsCsv,
  exportName,
  hostsCsv,
  kindsCsv,
  rangeLabel,
  replySeries,
  totals,
  trafficQuery,
  type ExportKind,
  type RangeId,
} from "../historyData";
import { saveExport } from "../historyApi";
import { exportToast } from "../toastText";
import { showToast } from "../toastStore";
import Loading from "../Loading";
import RangeButtons from "../RangeButtons";
import SummaryBar from "../SummaryBar";
import { appItems, hostItems, kindItems, matching } from "../trafficData";
import type { ScopeTotals } from "../types";
import UsageList from "../UsageList";
import { createTraffic } from "../useHistory";

const RANGES: { id: RangeId; label: string }[] = (["5m", "1h", "24h", "7d", "30d", "1y"] as const).map((id) => ({
  id,
  label: rangeLabel(id),
}));

const NO_SCOPES: ScopeTotals = {
  internet: { up: 0, down: 0 },
  local: { up: 0, down: 0 },
  unclassified: { up: 0, down: 0 },
};

interface Props {
  /** The top-bar search: narrows the three lists. */
  query: string;
  connected: boolean;
  inTauri: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  /** Called with the apps being listed, so the shell can fetch their icons. */
  onApps: (apps: { app: string }[]) => void;
}

/**
 * What used the connection, and who it talked to: a graph for a range, the
 * apps, hosts and traffic types behind it, and the internet / local split.
 */
export default function Traffic(props: Props) {
  const [range, setRange] = createSignal<RangeId>("1h");

  const traffic = createTraffic(() => {
    const id = range();
    return { key: id, build: (now) => trafficQuery(id, now) };
  }, props.inTauri);

  // The reply brings its own bucket: while the next range loads, the old one stays up.
  const chart = createMemo(() => {
    const reply = traffic.data();
    if (!reply || reply.buckets.length === 0) return null;
    const bucket = traffic.bucket();
    const series = replySeries(reply, bucket, Date.now() / 1000);
    return { series, window: [series.t[0], series.t[series.t.length - 1] + bucket] as [number, number] };
  });
  const sum = createMemo(() => {
    const reply = traffic.data();
    return reply ? totals(reply) : { up: 0, down: 0 };
  });
  const grand = () => sum().up + sum().down;

  const apps = createMemo(() => matching(appItems(traffic.data() ?? { apps: [] }), props.query));
  const hosts = createMemo(() => matching(hostItems(traffic.data() ?? { hosts: [] }), props.query));
  const kinds = createMemo(() => matching(kindItems(traffic.data() ?? { kinds: [] }), props.query));

  const unavailable = () => traffic.failed() || !props.connected;
  const loading = () => !unavailable() && traffic.data() === null;
  const emptyText = () => {
    if (unavailable()) return "Traffic is not available. It shows here once the Sluice service is running.";
    const q = props.query.trim();
    return q === "" ? "No traffic recorded in this range yet." : `Nothing matches “${q}”`;
  };

  const pickRange = (id: RangeId) => setRange(id);

  const save = async (what: ExportKind) => {
    const reply = traffic.data();
    if (!reply || !traffic.fresh()) return;
    const text = {
      usage: () => bucketsCsv(reply, traffic.bucket()),
      apps: () => appsCsv(reply),
      hosts: () => hostsCsv(reply),
      types: () => kindsCsv(reply),
    }[what]();
    try {
      const where = await saveExport(exportName(what, range(), new Date()), text, props.inTauri);
      const t = exportToast({ where });
      showToast(t.message, t.tone);
    } catch (error) {
      const t = exportToast({ error });
      showToast(t.message, t.tone);
    }
  };

  const exports: { what: ExportKind; label: string }[] = [
    { what: "usage", label: "Chart" },
    { what: "apps", label: "Apps" },
    { what: "hosts", label: "Hosts" },
    { what: "types", label: "Traffic types" },
  ];

  return (
    <>
      <section class="card panel traffic-chart">
        <div class="panel__head">
          <h2 class="panel__title">Network usage</h2>
          <div class="legend">
            <span class="legend__item"><span class="legend__down" />Download</span>
            <span class="legend__item"><span class="legend__up" />Upload</span>
          </div>
          <RangeButtons ranges={RANGES} value={range()} onChange={pickRange} label="Time range" />
        </div>
        <div class="history-totals">
          <span class="down">↓ {formatBytes(sum().down)}</span>
          <span class="up">↑ {formatBytes(sum().up)}</span>
          <span class="traffic-exports">
            <span class="traffic-exports__label">Export CSV</span>
            {exports.map((e) => (
              <button type="button" class="text-btn" disabled={!traffic.fresh()} onClick={() => save(e.what)}>
                {e.label}
              </button>
            ))}
          </span>
        </div>
        <Show
          when={chart()}
          fallback={
            <div class="chart-note">
              <Show when={loading()} fallback={<p class="panel__empty">{emptyText()}</p>}>
                <Loading label="Reading traffic" />
              </Show>
            </div>
          }
        >
          {(c) => <ActivityChart series={c().series} window={c().window} stale={!traffic.fresh()} />}
        </Show>
      </section>

      <div class="traffic-lists">
        <UsageList
          title="Apps"
          items={apps()}
          grand={grand()}
          withIcons
          icons={props.icons}
          onApps={props.onApps}
          loading={loading()}
          empty={emptyText()}
        />
        <UsageList
          title="Hosts"
          items={hosts()}
          grand={grand()}
          withIcons
          icons={props.icons}
          onApps={props.onApps}
          loading={loading()}
          empty={emptyText()}
        />
        <UsageList
          title="Traffic type"
          items={kinds()}
          grand={grand()}
          withIcons={false}
          icons={props.icons}
          onApps={props.onApps}
          loading={loading()}
          empty={emptyText()}
        />
      </div>

      <SummaryBar down={sum().down} up={sum().up} scopes={traffic.data()?.scopes ?? NO_SCOPES} />
    </>
  );
}
