import { createMemo, createSignal, onMount, Show } from "solid-js";
import ActivityChart from "../ActivityChart";
import { formatBytes } from "../format";
import {
  appsCsv,
  bucketsCsv,
  exportName,
  hostsCsv,
  kindsCsv,
  viewJson,
  rangeLabel,
  rangeSecs,
  recentWindow,
  replySeries,
  totals,
  trafficQuery,
  windowQuery,
  type ExportKind,
  type RangeId,
} from "../historyData";
import { saveExport } from "../historyApi";
import { exportToast } from "../toastText";
import { showToast } from "../toastStore";
import FilterBar from "../FilterBar";
import Loading from "../Loading";
import RangeButtons from "../RangeButtons";
import Scrubber from "../Scrubber";
import { spikeSelection, visible, type Selection } from "../scrubberData";
import SummaryBar from "../SummaryBar";
import {
  appItems,
  chipsKey,
  filterOf,
  hostItems,
  markListed,
  kindItems,
  matching,
  selectedKeys,
  toggleChip,
  type Chip,
  type ChipDim,
  type UsageItem,
} from "../trafficData";
import type { ScopeTotals } from "../types";
import { isListed } from "../lists";
import { blockList } from "../listsStore";
import UsageList from "../UsageList";
import { createRecent, createTraffic } from "../useHistory";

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
  const [chips, setChips] = createSignal<Chip[]>([]);
  // The part of the range picked on the scrubber, if any.
  const [picked, setPicked] = createSignal<Selection | null>(null);
  const filter = createMemo(() => filterOf(chips()));

  // The whole range: the graph when nothing is picked, and always the scrubber's strip.
  // With a part picked it is read less often, as it only backs the strip.
  const whole = createTraffic(
    () => {
      const id = range();
      const f = filter();
      return { key: `${id}|${chipsKey(chips())}`, build: (now) => trafficQuery(id, now, f) };
    },
    props.inTauri,
    () => (picked() === null ? 2_000 : 10_000),
  );

  const overview = createMemo(() => {
    const reply = whole.data();
    if (!reply || reply.buckets.length === 0) return null;
    const bucket = whole.bucket();
    const first = reply.buckets[0].start;
    const last = reply.buckets[reply.buckets.length - 1].start;
    return {
      bucket,
      window: [first, last + bucket] as [number, number],
      values: reply.buckets.map((b) => b.up + b.down),
    };
  });

  // The picked part, unless the overview has moved past it.
  const sel = createMemo(() => {
    const o = overview();
    const p = picked();
    return o !== null && visible(p, o.window[0]) ? p : null;
  });

  // The picked part, read at a resolution of its own.
  const part = createTraffic(
    () => {
      const s = sel();
      if (s === null) return null;
      const f = filter();
      return {
        key: `${range()}|${chipsKey(chips())}|${s.from}|${s.to ?? "now"}`,
        build: (now) => windowQuery(s.from, s.to, now, f),
      };
    },
    props.inTauri,
  );

  // What the screen shows: the picked part once it has arrived, until then the whole range.
  const traffic = createMemo(() => (sel() !== null && part.data() !== null ? part : whole));
  const fresh = () => (sel() !== null ? part.data() !== null && part.fresh() : whole.fresh());

  // The 5 m graph is drawn from the service's five-second totals, which are kept in memory and have no
  // app, host or type, so it falls back to minute buckets once a filter or a window narrows the view.
  const fine = () => range() === "5m" && chips().length === 0 && sel() === null;
  const recent = createRecent(() => (fine() ? { key: "recent", build: () => null } : null), props.inTauri);

  // What the graph draws, and what the chart export saves: fine buckets when there are any, else the reply's.
  const graph = createMemo(() => {
    const r = recent.data();
    const fineWindow = fine() && r ? recentWindow(r, rangeSecs("5m")) : null;
    // `drawn` also has the buckets just before the window, which the chart keeps off screen on the left.
    if (fineWindow && r) return { buckets: fineWindow.buckets, drawn: r.buckets, bucket: r.bucket_secs, window: fineWindow.window };
    const reply = traffic().data();
    if (!reply || reply.buckets.length === 0) return null;
    return { buckets: reply.buckets, drawn: reply.buckets, bucket: traffic().bucket(), window: null };
  });

  // The reply brings its own bucket: while the next range loads, the old one stays up.
  const chart = createMemo(() => {
    const g = graph();
    if (!g) return null;
    const series = replySeries({ buckets: g.drawn }, g.bucket, Date.now() / 1000);
    // One bucket is a single point, which draws nothing: show it as a level line.
    if (series.t.length === 1) {
      series.t.push(series.t[0] + g.bucket - 1);
      series.down.push(series.down[0]);
      series.up.push(series.up[0]);
    }
    const window = g.window ?? ([series.t[0], series.t[series.t.length - 1] + g.bucket] as [number, number]);
    // A range that ends now scrolls with the clock, a bucket behind so the newest one slides in. The whole
    // graph only: a picked part is a fixed stretch, and day buckets move too slowly to show it.
    const length = window[1] - window[0];
    // The left edge must not pass the oldest bucket, or the line stops short of the axis. The fine graph
    // has older buckets to draw. Otherwise the span gives up two buckets, unless that is too much of it.
    const span = g.window ? length : length - 2 * g.bucket;
    const follow =
      sel() === null && g.bucket < 86400 && span >= 20 * g.bucket ? { span, lag: g.bucket } : undefined;
    return { series, window, follow };
  });
  const sum = createMemo(() => {
    const reply = traffic().data();
    return reply ? totals(reply) : { up: 0, down: 0 };
  });
  const grand = () => sum().up + sum().down;

  const apps = createMemo(() => matching(appItems(traffic().data() ?? { apps: [] }), props.query));
  onMount(() => void blockList.load());
  const hosts = createMemo(() => {
    const items = hostItems(traffic().data() ?? { hosts: [] });
    const bad = blockList.state().data;
    return matching(bad ? markListed(items, (host) => isListed(bad, host)) : items, props.query);
  });
  const kinds = createMemo(() => matching(kindItems(traffic().data() ?? { kinds: [] }), props.query));

  const toggle = (chip: Chip) => setChips((c) => toggleChip(c, chip));
  const toggleRow = (dim: ChipDim) => (item: UsageItem) => toggle({ dim, key: item.key, label: item.name });
  const toggleScope = (scope: "internet" | "local") =>
    toggle({ dim: "scope", key: scope, label: scope === "internet" ? "Internet" : "Local network" });

  const unavailable = () => whole.failed() || !props.connected;
  const loading = () => !unavailable() && traffic().data() === null;
  const emptyText = () => {
    if (unavailable()) return "Traffic is not available. It shows here once the Sluice service is running.";
    const q = props.query.trim();
    if (q !== "") return `Nothing matches “${q}”`;
    if (chips().length > 0) return "No traffic matches the filters.";
    return sel() !== null ? "No traffic recorded in the selected time." : "No traffic recorded in this range yet.";
  };

  // A picked part belongs to one range; the filters carry over.
  const pickRange = (id: RangeId) => {
    setPicked(null);
    setRange(id);
  };

  // A click on the graph picks that moment, and the lists show what used it.
  const pickSpike = (t: number) => {
    const o = overview();
    const g = graph();
    // While the graph still shows something else, its times mean nothing.
    if (!o || !g || unavailable() || !fresh()) return;
    const spike = spikeSelection(t, g.bucket, o.window[0], o.window[1]);
    if (spike) setPicked(spike);
  };

  const save = async (what: ExportKind) => {
    const reply = traffic().data();
    if (!reply || !fresh()) return;
    const text = {
      usage: () => bucketsCsv({ buckets: graph()?.buckets ?? reply.buckets }, graph()?.bucket ?? traffic().bucket()),
      apps: () => appsCsv(reply),
      hosts: () => hostsCsv(reply),
      types: () => kindsCsv(reply),
      // The reply's own buckets, so that one file agrees with itself.
      all: () => viewJson(reply, filter()),
    }[what]();
    try {
      const where = await saveExport(exportName(what, sel() !== null ? "selection" : range(), new Date()), text, props.inTauri);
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
        <FilterBar chips={chips()} onRemove={toggle} onClear={() => setChips([])} />
        <div class="history-totals">
          <span class="down">↓ {formatBytes(sum().down)}</span>
          <span class="up">↑ {formatBytes(sum().up)}</span>
          <span class="traffic-exports">
            <span class="traffic-exports__label">Export CSV</span>
            {exports.map((e) => (
              <button type="button" class="text-btn" disabled={!fresh()} onClick={() => save(e.what)}>
                {e.label}
              </button>
            ))}
            <button type="button" class="text-btn" disabled={!fresh()} onClick={() => save("all")}>
              All as JSON
            </button>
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
          {(c) => <ActivityChart series={c().series} window={c().window} follow={c().follow} stale={!fresh()} onPick={pickSpike} />}
        </Show>
        <Show when={overview()}>
          {(o) => (
            <Scrubber
              values={o().values}
              window={o().window}
              bucket={o().bucket}
              value={sel()}
              onChange={setPicked}
              disabled={unavailable()}
            />
          )}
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
          selected={selectedKeys(chips(), "app")}
          onToggle={toggleRow("app")}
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
          selected={selectedKeys(chips(), "host")}
          onToggle={toggleRow("host")}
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
          selected={selectedKeys(chips(), "kind")}
          onToggle={toggleRow("kind")}
        />
      </div>

      <SummaryBar
        down={sum().down}
        up={sum().up}
        scopes={traffic().data()?.scopes ?? NO_SCOPES}
        scope={filter().scope}
        onScope={toggleScope}
      />
    </>
  );
}
