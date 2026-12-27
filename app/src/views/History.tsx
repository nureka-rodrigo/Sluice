// What moved in the last minutes, days or months, drawn like Now, and which apps, hosts and types of
// traffic it was. A click on a moment shows what caused it.
import { createEffect, createMemo, createSignal, For, lazy, onMount, Show } from "solid-js";
import Bed, { BedNote } from "../Bed";
import Choice from "../Choice";
import { formatBytes } from "../format";
import { resting } from "../headline";
import { saveExport } from "../historyApi";
import {
  appsCsv,
  bucketsCsv,
  exportName,
  hostsCsv,
  kindsCsv,
  rangeSecs,
  refreshMs,
  totals,
  utcOffsetSecs,
  viewJson,
  type ExportKind,
  type RangeId,
} from "../historyData";
import { askedFor, claimsOf, countText, DIM, rowsOf, type List } from "../historyRows";
import { byDay, chips, list, part, range, setChips, setList, setPart, showRange, timeQuery, toggle } from "../historyStore";
import { edgeText, historyTitle, mostlyText, periodText, wholeText } from "../historyWords";
import { CloseIcon } from "../icons";
import { countryName, isListed } from "../lists";
import { blockList } from "../listsStore";
import { connected, status, water } from "../liveStore";
import { shown } from "../look/lookStore";
import { createCountries } from "../map/countries";
import { placesPast } from "../map/places";
import Menu from "../Menu";
import { plainName } from "../names";
import PictureChoice from "../PictureChoice";
import type { Claim } from "../picture/lanes";
import { around, pastOf } from "../picture/past";
import { liveScene, pastScene, secondsScene, type Scene } from "../picture/scene";
import { DRY, type Water } from "../picture/streams";
import { covered, iconsOnly, openApp, query, setQuery } from "../place";
import { Amount } from "../Rate";
import Scrubber from "../Scrubber";
import { visible, type Selection } from "../scrubberData";
import { service } from "../serviceStore";
import Stage, { Lane, type Spot } from "../Stage";
import { showToast } from "../toastStore";
import { exportToast } from "../toastText";
import { matching, scopeBars, selectedKeys, sharePct, total, type UsageItem } from "../trafficData";
import type { ByteTotals, TrafficFilter, TrafficReply } from "../types";
import { UsageBar } from "../Usage";
import { createTraffic } from "../useHistory";

const PastMap = lazy(() => import("../map/PastMap"));

const RANGES: { value: RangeId; label: string }[] = [
  { value: "5m", label: "5 min" },
  { value: "1h", label: "Hour" },
  { value: "24h", label: "Day" },
  { value: "7d", label: "Week" },
  { value: "30d", label: "Month" },
  { value: "1y", label: "Year" },
];
const LISTS: { value: List; label: string }[] = [
  { value: "apps", label: "Apps" },
  { value: "hosts", label: "Hosts" },
  { value: "countries", label: "Countries" },
  { value: "types", label: "Types" },
];
/** One of each list, for the line that says what a click does. */
const ONE: Record<List, string> = { apps: "app", hosts: "host", countries: "country", types: "type" };
const EXPORTS: { what: ExportKind; label: string }[] = [
  { what: "usage", label: "Usage over time (CSV)" },
  { what: "apps", label: "Apps (CSV)" },
  { what: "hosts", label: "Hosts (CSV)" },
  { what: "types", label: "Types of traffic (CSV)" },
  { what: "all", label: "Everything (JSON)" },
];
/** While a part is on show, the rest only backs the strip. */
const STRIP_EVERY_MS = 10_000;

/** An answer of the service with what it answers. */
interface Shown {
  key: string;
  range: RangeId;
  part: Selection | null;
  filter: TrafficFilter;
  reply: TrafficReply;
}

export default function History() {
  onMount(() => void blockList.load());

  // Find narrows the rows, and the picture to what it finds. It looks through the last answer, whose
  // list of the kind on show has everything, whatever is found in it.
  const listed = () => {
    const bad = blockList.state().data;
    return (host: string) => bad !== null && isListed(bad, host);
  };
  const [latest, setLatest] = createSignal<TrafficReply | null>(null);
  const typed = () => query().trim() !== "";
  const mapped = () => shown().picture === "map";
  const countries = createCountries(() => mapped() || list() === "countries" || chips().some((c) => c.dim === "country"));
  // The list was removed or cannot be read, and nothing can be asked of it any more.
  createEffect(() => {
    if (!countries.missing()) return;
    if (list() === "countries") setList("apps");
    if (chips().some((c) => c.dim === "country")) setChips((all) => all.filter((c) => c.dim !== "country"));
  });
  const places = createMemo(() => (latest() && countries.data() ? placesPast(latest()!.hosts, countries.data()!) : null));
  const hostsIn = (code: string) => places()?.hostsOf.get(code) ?? [];
  /** A country is picked out, and which hosts are in it is not known before the first answer. */
  const unplaced = () => places() === null && chips().some((c) => c.dim === "country");
  const found = createMemo(() =>
    typed() && latest()
      ? matching(rowsOf(latest()!, list(), undefined, countries.data()), query())
          .map((r) => r.key)
          .filter((key) => list() !== "countries" || key !== "")
      : null,
  );
  const asked = createMemo(() => askedFor(chips(), list(), found(), hostsIn), undefined, { equals: (a, b) => JSON.stringify(a) === JSON.stringify(b) });
  const spec = (id: RangeId, of: Selection | null) => {
    const filter = asked();
    return { key: JSON.stringify([id, of, filter]), build: (now: Date) => timeQuery(id, of, now, filter) };
  };

  // All of the range: the picture as long as no part of it is picked, and always the strip.
  const whole = createTraffic(
    () => (connected() ? spec(range(), null) : null),
    () => Math.max(part() === null ? 0 : STRIP_EVERY_MS, refreshMs(rangeSecs(range()))),
  );
  const overview = createMemo(() => {
    const reply = whole.data();
    if (!reply || reply.buckets.length === 0) return null;
    const { buckets, bucket_secs: bucket } = reply;
    // Drawn like the picture, so the minute that has only begun does not look like the end of it all.
    const { water, from, to } = pastOf(reply, { now: Date.now() / 1000, offset: utcOffsetSecs(new Date()), whole: false, step: bucket })!;
    const { at, streams } = water;
    const window: [number, number] = [from, to];
    const values = buckets.map((_, i) => streams.reduce((n, q) => n + q.down[i + 1] + q.up[i + 1], 0));
    return { bucket, window, values: at.length > 0 ? values : [] };
  });
  // Time moves on, and with it the range, in the end past a part that was picked.
  createEffect(() => {
    const o = overview();
    if (part() !== null && o !== null && whole.fresh() && !visible(part(), o.window[0])) setPart(null);
  });
  const detail = createTraffic(
    () => (connected() && part() !== null ? spec(range(), part()) : null),
    // What is over does not change any more.
    () => (part()?.to === null ? refreshMs(Date.now() / 1000 - part()!.from) : refreshMs(Infinity)),
  );
  const reading = () => (part() === null ? whole : detail);
  createEffect(() => setLatest(reading().data()));

  /** What is on show, all from one answer. The last one stays while the next is on its way. */
  const show = createMemo<Shown | null>((was) => {
    if (!connected()) return null;
    const { data, fresh, failed, key } = reading();
    const reply = data();
    if (reply === null) return failed() ? null : was;
    if (unplaced()) return was;
    return fresh() ? { key: key(), range: range(), part: part(), filter: asked(), reply } : was;
  }, null);
  const now = createMemo(() => (show(), new Date()));
  const past = createMemo(() => {
    const s = show();
    if (s === null) return null;
    const { apps, hosts, kinds, scope } = s.filter;
    const all = apps.length + hosts.length + kinds.length === 0 && scope === null;
    return pastOf(s.reply, { now: now().getTime() / 1000, offset: utcOffsetSecs(now()), whole: all });
  });

  /** The last minutes are known second by second, for as long as nothing but apps is picked out. */
  const flowing = createMemo<Water | null>(() => {
    const s = show();
    if (s === null || s.range !== "5m" || s.filter.hosts.length + s.filter.kinds.length > 0 || s.filter.scope !== null) return null;
    const { at, streams } = water();
    const only = s.filter.apps;
    return { at, streams: only.length === 0 ? streams : streams.filter((q) => only.includes(q.app)) };
  });

  const items = createMemo(() => {
    if (show() === null) return [];
    const all = rowsOf(show()!.reply, list(), listed(), countries.data());
    const of = chips().filter((c) => c.dim === "country");
    if (list() !== "hosts" || of.length === 0) return all;
    // The service lists every host, whichever are picked out. Of a country only its own are of interest.
    const own = new Set([...of.flatMap((c) => hostsIn(c.key)), ...chips().filter((c) => c.dim === "host").map((c) => c.key)]);
    return all.filter((i) => own.has(i.key));
  });
  const byKey = createMemo(() => new Map(items().map((i) => [i.key, i])));
  const rows = createMemo(() => matching(items(), query()));
  const claims = createMemo(() => claimsOf(rows(), typed() ? [] : chips(), list()));
  const most = createMemo(() => rows().reduce((n, i) => Math.max(n, total(i)), 0));
  const chosen = createMemo(() => selectedKeys(chips(), DIM[list()]));

  const scene = createMemo<Scene>(() => {
    const [s, p, flow] = [show(), past(), flowing()];
    if (s === null || p === null) return liveScene(DRY, rangeSecs(range()));
    if (flow === null || shown().picture === "bars") return pastScene(s.key, p, byKey(), now());
    if (s.part === null) return liveScene(flow, rangeSecs(s.range));
    return secondsScene(flow, s.part.from, s.part.to);
  });
  const flows = createMemo<Claim[] | undefined>(() => {
    if (list() === "apps") return undefined;
    return scene().water.streams.map((q) => ({ app: q.app, name: plainName(q.app, q.name), weight: added(q.down) + added(q.up), shut: false }));
  });
  /** Other rows, or other amounts in them. Those picked out in this very list change neither. */
  const set = () => {
    const s = show();
    return s === null ? "" : JSON.stringify([s.range, s.part, list(), query(), chips().filter((c) => c.dim !== DIM[list()])]);
  };

  const sums = createMemo(() => (show() ? totals(show()!.reply) : null));
  const failed = () => connected() && show() === null && reading().failed();
  const title = () => {
    if (status() === null) return "";
    if (!connected()) return resting(service());
    if (failed()) return "The history cannot be read";
    const s = show();
    return s === null ? "" : historyTitle(total(sums()!), periodText(s.range, s.part, byDay(s.range), now()));
  };
  const mostly = () => mostlyText((show()?.reply.streams ?? []).map((q) => ({ app: q.app, name: q.name, down: added(q.down), up: added(q.up) })));
  const nothing = () => sums() !== null && total(sums()!) === 0;

  const pick = (t: number) => {
    const p = past();
    if (p === null || !reading().fresh()) return;
    const at = around(p, t, Date.now() / 1000);
    if (at !== null) setPart(at);
  };
  /** A click on the strip may be anywhere in the range, whatever part is on show. */
  const pickInRange = (t: number) => {
    const reply = whole.data();
    const p = reply && pastOf(reply, { now: Date.now() / 1000, offset: utcOffsetSecs(new Date()), whole: false });
    const at = p && around(p, t, Date.now() / 1000);
    if (at) setPart(at);
  };

  const save = async (what: ExportKind) => {
    const s = show();
    if (s === null) return;
    const text = {
      usage: () => bucketsCsv(s.reply, s.reply.bucket_secs),
      apps: () => appsCsv(s.reply),
      hosts: () => hostsCsv(s.reply),
      types: () => kindsCsv(s.reply),
      all: () => viewJson(s.reply, s.filter),
    }[what]();
    const told = await saveExport(exportName(what, s.part === null ? s.range : "selection", new Date()), text).then(
      (where) => exportToast({ where }),
      (error) => exportToast({ error }),
    );
    showToast(told.message, told.tone);
  };

  const moved = createMemo(() => (mapped() && show() && countries.data() ? placesPast(show()!.reply.hosts, countries.data()!) : null));
  const toggleCountry = (code: string) => toggle({ dim: "country", key: code, label: countryName(code) });
  const lists = () => LISTS.filter((l) => l.value !== "countries" || countries.here());

  const showList = (next: List) => {
    // What was typed was meant for the other list.
    setQuery("");
    setList(next);
  };

  return (
    <div class="view history" classList={{ "view--waits": connected() && show() !== null && !reading().fresh() }}>
      <div class="view__head">
        <div class="view__sea">
          <div class="view__words">
            <h1 class="view__title">{title() || "\u00a0"}</h1>
            <p class="view__totals">
              <Show when={sums()}>
                {(s) => (
                  <>
                    <Amount bytes={s().down} way="down" />
                    <Amount bytes={s().up} way="up" />
                    <span class="view__mostly">{mostly()}</span>
                  </>
                )}
              </Show>
            </p>
          </div>
          <div class="view__choices">
            <PictureChoice />
            <Choice name="range" label="Time" options={RANGES} value={range()} onPick={(id) => showRange(id)} />
          </div>
          <Show when={chips().length > 0 || ((list() !== "apps" || moved() !== null) && show() !== null)}>
            <Only one={list() === "apps" ? "country" : ONE[list()]} />
          </Show>
        </div>
        <div class="view__land onland" inert={covered()}>
          <Show when={!iconsOnly()}>
            <div class="history__bank">
              <Choice name="list" label="Show" options={lists()} value={list()} onPick={showList} />
              <Menu label="Save as" items={EXPORTS.map((e) => ({ label: e.label, onPick: () => void save(e.what) }))} disabled={show() === null} />
            </div>
          </Show>
        </div>
      </div>

      <Stage
        scene={scene()}
        map={(at) => (
          <PastMap
            moved={moved()}
            time={show() ? capital(periodText(show()!.range, show()!.part, byDay(show()!.range), now())) : ""}
            pointed={list() === "countries" ? at.only() : null}
            chosen={selectedKeys(chips(), "country")}
            missing={connected() && !failed() && countries.missing()}
            onPoint={(code) => list() === "countries" && at.point(code)}
            onPick={toggleCountry}
          />
        )}
        label={LISTS.find((l) => l.value === list())!.label}
        gates={list() === "apps"}
        claims={claims()}
        set={set()}
        flows={flows()}
        all={claims()}
        heads={["Share", "Down", "Up", "Total"]}
        count={show() === null ? "" : countText(rows().filter((r) => list() !== "countries" || r.key !== "").length, list(), typed())}
        takesTime
        onPick={(key, t) => {
          if (t !== null) pick(t);
          else if (key !== null && list() === "apps") openApp(key, byKey().get(key)?.name ?? "");
          else if (key !== null) toggle({ dim: DIM[list()], key, label: byKey().get(key)?.name ?? key });
        }}
        over={
          <Show when={connected()} fallback={<Bed />}>
            <Show when={failed()}>
              <BedNote text="The Sluice service could not read what it kept. It is asked again every few seconds." />
            </Show>
            <Show when={nothing()}>
              <Show
                when={chips().length > 0}
                fallback={
                  <Show when={show()?.part}>
                    <BedNote text="Nothing moved in this time.">
                      <button type="button" class="do" onClick={() => setPart(null)}>{wholeText(range())}</button>
                    </BedNote>
                  </Show>
                }
              >
                <BedNote text="Nothing matches all of the filters.">
                  <button type="button" class="do" onClick={() => setChips([])}>Clear the filters</button>
                </BedNote>
              </Show>
            </Show>
          </Show>
        }
      >
        {(spot) => <Row spot={spot} item={byKey().get(spot.key)} most={most()} all={sums() ? total(sums()!) : 0} chosen={chosen().has(spot.key)} />}
      </Stage>

      <div class="view__foot history__foot">
        <Show when={overview()} fallback={<i />}>
          {(o) => (
            <Scrubber
              values={o().values}
              window={o().window}
              bucket={o().bucket}
              value={part()}
              onChange={setPart}
              onClick={pickInRange}
              say={(of) => capital(periodText(range(), of, byDay(range()), new Date()))}
              sayEnd={(t, which) => edgeText(t, which, byDay(range()), new Date())}
              whole={wholeText(range())}
            />
          )}
        </Show>
        <div class="history__land onland" inert={covered() || iconsOnly()}>
          <Show when={show() !== null}>
            <Scopes reply={show()!.reply} scope={asked().scope} />
          </Show>
        </div>
      </div>
    </div>
  );
}

const added = (values: number[]) => values.reduce((n, v) => n + v, 0);
const capital = (text: string) => text[0].toUpperCase() + text.slice(1);

/** What was picked out, each with a way to drop it again. */
function Only(props: { one: string }) {
  return (
    <div class="only" role="group" aria-label="Filters">
      <span class="only__word">
        {chips().length > 0 ? "Only" : `Click a ${props.one} to see nothing but its traffic`}
      </span>
      <For each={chips()}>
        {(chip) => (
          <button type="button" class="only__one" aria-label={`Drop ${chip.label}`} title="Show everything else again" onClick={() => toggle(chip)}>
            <span class="only__name">{chip.label}</span>
            <CloseIcon size={15} />
          </button>
        )}
      </For>
      <Show when={chips().length > 1}>
        <button type="button" class="link" onClick={() => setChips([])}>
          Clear
        </button>
      </Show>
    </div>
  );
}

const NOTHING: UsageItem = { key: "", name: "", sub: "", iconApp: null, up: 0, down: 0 };

function Row(props: { spot: Spot; item: UsageItem | undefined; most: number; all: number; chosen: boolean }) {
  const { spot } = props;
  const item = () => props.item ?? NOTHING;
  const isApp = () => list() === "apps";
  const share = () => sharePct(item(), props.all);
  const click = () => {
    if (isApp()) openApp(spot.key, spot.name());
    else toggle({ dim: DIM[list()], key: spot.key, label: spot.name() });
  };
  return (
    <Lane
      spot={spot}
      icon={isApp() ? spot.key : list() === "hosts" ? (item().iconApp ?? "") : null}
      gate={isApp()}
      tail={list() === "hosts"}
      sub={item().sub}
      warn={item().warn}
      silent={total(item()) === 0}
      chosen={props.chosen}
      picks={!isApp()}
      title={isApp() ? spot.key : spot.name()}
      onOpen={spot.key === "" ? undefined : click}
      figure={<Amount bytes={total(item())} />}
      bar={<UsageBar item={item()} most={props.most} />}
      figures={
        <>
          <Amount bytes={item().down} way="down" />
          <Amount bytes={item().up} way="up" />
        </>
      }
      cells={
        <>
          <span role="cell" class="lane__line sharing">
            <span><UsageBar item={item()} most={props.most} /></span>
            <span class="flow">{share() > 0 && share() < 1 ? "<1" : Math.round(share())} %</span>
          </span>
          <span role="cell"><Amount bytes={item().down} /></span>
          <span role="cell"><Amount bytes={item().up} /></span>
          <span role="cell"><Amount bytes={total(item())} /></span>
        </>
      }
    />
  );
}

/** How much left the house, and how much stayed in it. */
function Scopes(props: { reply: TrafficReply; scope: TrafficFilter["scope"] }) {
  const bars = () => scopeBars(props.reply.scopes);
  const One = (at: { scope: "internet" | "local"; label: string; value: ByteTotals }) => (
    <button
      type="button"
      class="scopes__one"
      aria-pressed={props.scope === at.scope}
      title={`${formatBytes(at.value.down)} down, ${formatBytes(at.value.up)} up`}
      onClick={() => toggle({ dim: "scope", key: at.scope, label: at.label })}
    >
      <span>{at.label}</span>
      <span><UsageBar item={at.value} most={bars().max} /></span>
      <span class="flow">{formatBytes(total(at.value))}</span>
    </button>
  );
  return (
    <div class="scopes" role="group" aria-label="Where to">
      <One scope="internet" label="Internet" value={bars().internet} />
      <One scope="local" label="Local network" value={bars().local} />
      <Show when={total(props.reply.scopes.unclassified) > 0}>
        <p class="scopes__rest" title="No connection was found that these bytes belong to">
          Not known where <span class="flow">{formatBytes(total(props.reply.scopes.unclassified))}</span>
        </p>
      </Show>
    </div>
  );
}
