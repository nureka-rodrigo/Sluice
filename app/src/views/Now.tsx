// What the network is doing now: a picture of the last minute, and beside it the apps with their gates.
import { createEffect, createMemo, createSignal, createUniqueId, For, onCleanup, onMount, Show } from "solid-js";
import AppIcon from "../AppIcon";
import { createAttention } from "../attention";
import Choice from "../Choice";
import CutOff from "../CutOff";
import Facts from "../Facts";
import { formatBytes } from "../format";
import Gate from "../Gate";
import { SHUT } from "../gateRules";
import { cutOff, dragged, gateFor, limitNow } from "../gateStore";
import { headline, hold, resting, type Held } from "../headline";
import { todayQuery } from "../historyData";
import { withLimited } from "../limits";
import { limits } from "../limitsStore";
import { connected, refills, snap, status, water } from "../liveStore";
import { PICTURES, type Picture as Kind } from "../look/look";
import { changeLook, shown } from "../look/lookStore";
import { plainName } from "../names";
import News from "../News";
import { arrange, NO_LANES, type Claim, type Lanes } from "../picture/lanes";
import type { GateAt } from "../picture/paint";
import Picture from "../picture/Picture";
import { layRows, MOST_LANES, rowMiddle } from "../picture/rows";
import { moved, type Stream } from "../picture/streams";
import { keepPlaces, sparkLine, tableRows } from "../picture/table";
import { covered, iconsOnly, openApp, opened, query } from "../place";
import Rate from "../Rate";
import { act, service, serviceNote } from "../serviceStore";
import { elevatedAction } from "../settings";
import { createHistory } from "../useHistory";

/** Seconds of the past on show. */
const SPAN_S = 75;
/** The headline speaks of these last seconds, in which this many bytes are nothing. */
const RECENT_S = 10;
const QUIET = 20_000;
/** Gates fall one after another when everything is cut off. */
const FALL_MS = 55;
/** Seconds in a line of the table. */
const LINE_S = 60;

const NAMES: Record<Kind, string> = { river: "River", chart: "Chart", bars: "Bars", table: "Table" };
const KINDS = PICTURES.map((value) => ({ value, label: NAMES[value] }));

export default function Now() {
  let stage!: HTMLDivElement;
  const [height, setHeight] = createSignal(0);
  onMount(() => {
    const watch = new ResizeObserver(() => setHeight(stage.clientHeight));
    watch.observe(stage);
    onCleanup(() => watch.disconnect());
  });

  const table = () => shown().picture === "table";
  const bank = createAttention<HTMLDivElement>();
  // The app pointed at, in the picture or on the bank.
  const [onWater, setOnWater] = createSignal<string | null>(null);
  const [onBank, setOnBank] = createSignal<string | null>(null);
  // A plate that is dragged matters more than what the pointer passes on the way.
  const only = () => {
    const app = dragged()?.app ?? onBank() ?? opened()?.app ?? null;
    return lanes().list.some((l) => l.app === app) ? app : null;
  };

  const today = createHistory(() => (connected() ? { key: "today", build: todayQuery } : null));

  const newest = () => water().at[water().at.length - 1] ?? 0;
  const streams = createMemo(() => new Map<string, Stream>(connected() ? water().streams.map((s) => [s.app, s]) : []));
  const rates = createMemo(() => new Map(snap().apps.map((a) => [a.app, a.rate])));

  /** Every app that has a place in the picture: those with traffic in sight, and those kept from having any. */
  const onNetwork = createMemo<Claim[]>(() => {
    if (!connected()) return [];
    const { at } = water();
    const list = new Map<string, Claim>();
    for (const s of streams().values()) {
      const weight = moved(at, s, newest() - SPAN_S);
      if (weight > 0) list.set(s.app, { app: s.app, name: plainName(s.app, s.name), weight, shut: cutOff() });
    }
    for (const r of limits()?.rules ?? []) {
      if (!r.blocked || !r.active) continue;
      list.set(r.app, { app: r.app, name: plainName(r.app, r.name), weight: list.get(r.app)?.weight ?? 0, shut: true });
    }
    return [...list.values()];
  });
  const matches = (a: { app: string; name: string }) => {
    const q = query().trim().toLowerCase();
    return a.name.toLowerCase().includes(q) || a.app.toLowerCase().includes(q);
  };
  const claims = createMemo(() => onNetwork().filter(matches));

  const rows = createMemo(() => layRows(height(), shown().scale, shown().spacing));
  let arranged = "";
  const lanes = createMemo<Lanes>((was) => {
    // Another set of apps, not the same ones with other traffic.
    const set = `${refills()} ${query()}`;
    const fresh = set !== arranged;
    arranged = set;
    return arrange(was, claims(), { room: rows().room, now: performance.now() / 1000, hold: bank.there() && !fresh, fresh });
  }, NO_LANES);

  const list = createMemo(() =>
    table() ? tableRows(claims(), withLimited(snap().apps, limits()).filter(matches), today.data()?.apps.filter(matches) ?? null) : [],
  );
  const usedToday = createMemo(() => new Map(list().map((r) => [r.app, r.today])));
  /** The apps of the rows, from the top. */
  const apps = createMemo<string[]>((was) => {
    if (!table()) return lanes().list.map((l) => l.app);
    const next = list().map((r) => r.app);
    return bank.there() ? keepPlaces(was, next) : next;
  }, []);
  const nameOf = createMemo(() => new Map([...lanes().list, ...list()].map((a) => [a.app, a.name])));
  const more = () => (table() ? 0 : claims().length - lanes().list.length);

  // How many gates have fallen since everything was cut off. They rise the same way.
  const [fallen, setFallen] = createSignal(cutOff() ? Infinity : 0);
  createEffect(() => {
    const to = cutOff() ? Infinity : 0;
    if (table() || shown().motion === "still") {
      setFallen(to);
      return;
    }
    const timer = setInterval(() => {
      setFallen((n) => (to > 0 ? (n >= MOST_LANES ? Infinity : n + 1) : Math.max(0, Math.min(n, MOST_LANES) - 1)));
      if (fallen() === to) clearInterval(timer);
    }, FALL_MS);
    onCleanup(() => clearInterval(timer));
  });

  const gates = createMemo<GateAt[]>(() =>
    lanes().list.map((l, i) => {
      const g = gateFor(l.app, i < fallen());
      const drag = dragged();
      return {
        y: rowMiddle(rows(), i),
        shut: drag?.app === l.app ? drag.depth : (g.plate ?? 0),
        cap: g.held && g.plate !== SHUT ? limitNow(l.app).cap : null,
      };
    }),
  );

  /** The wall between the openings, from the top of the stage down. */
  const wall = createMemo(() => {
    const { first, height: row, open } = rows();
    const n = apps().length;
    const end = Math.max(height(), first + n * row);
    const pieces: { top: number; height: number }[] = [];
    let top = 0;
    for (let i = 0; i < n; i++) {
      const opening = first + row * (i + 0.5) - open / 2;
      pieces.push({ top, height: opening - top });
      top = opening + open;
    }
    return [...pieces, { top, height: end - top }];
  });

  const sums = () => {
    const sum = { down: 0, up: 0 };
    for (const a of snap().apps) {
      sum.down += a.rate.down_bps;
      sum.up += a.rate.up_bps;
    }
    return sum;
  };
  const sentence = createMemo<Held | null>((was) => {
    if (!connected() || snap().unix_ms === 0) return null;
    const { at, streams } = water();
    const parts = streams.map((s) => ({ app: s.app, name: s.name, bytes: moved(at, s, newest() - RECENT_S) }));
    return hold(was, headline(parts, QUIET), performance.now());
  }, null);
  const title = () => {
    if (cutOff()) return "Everything is cut off";
    // Not known yet is over in a moment, and not worth a sentence that goes away again.
    if (status() === null) return "";
    return connected() ? (sentence()?.text ?? "") : resting(service());
  };
  const count = () => {
    const all = onNetwork().length;
    if (query().trim() !== "") return apps().length === 0 ? "No app matches" : `${table() ? apps().length : claims().length} found`;
    if (table()) return `${apps().length} apps`;
    return `${all} ${all === 1 ? "app" : "apps"} on the network`;
  };

  return (
    <div class="now">
      <div class="now__head">
        <div class="now__sea">
          <div class="now__words">
            <h1 class="now__title">{title() || "\u00a0"}</h1>
            <p class="now__totals">
              <Show when={connected()}>
                <Rate bps={sums().down} way="down" />
                <Rate bps={sums().up} way="up" />
              </Show>
            </p>
          </div>
          <Choice name="picture" label="Picture" options={KINDS} value={shown().picture} onPick={(picture) => changeLook({ picture })} />
        </div>
        <div class="now__news onland" inert={covered()}>
          <Show when={!iconsOnly()}>
            <News />
          </Show>
        </div>
      </div>

      <div class="stage" classList={{ "stage--table": table(), "stage--named": named() }} ref={stage} style={sizes(rows())}>
        <Show when={!table()}>
          <Picture
            picture={shown().picture as Exclude<Kind, "table">}
            water={water()}
            lanes={lanes().list}
            gates={gates()}
            open={rows().open}
            span={SPAN_S}
            only={only()}
            onPoint={setOnWater}
            onPick={(app) => app !== null && openApp(app, nameOf().get(app) ?? "")}
          />
        </Show>
        <Show when={!connected() && serviceNote()}>
          {(note) => (
            <div class="bed" role="status">
              <p>{note().text}</p>
              <Show when={note().action}>
                {(a) => (
                  <button type="button" class="do do--main" disabled={a().busy} onClick={() => void act(elevatedAction(a().kind, false), a().kind)}>
                    {a().label}
                  </button>
                )}
              </Show>
            </div>
          )}
        </Show>
        <div class="stage__rows" style={{ height: `${rows().first + apps().length * rows().height}px` }}>
          <For each={wall()}>{(p) => <i class="stage__wall" style={{ top: `${p.top}px`, height: `${Math.max(0, p.height)}px` }} />}</For>
          <p class="stage__count onland">
            <Show when={connected()}>
              <span classList={{ unseen: iconsOnly() }}>{count()}</span>
            </Show>
          </p>
          <div class="stage__list" role={table() ? "table" : "list"} aria-label="Apps" {...bank.handlers}>
            <Show when={table()}>
              <div class="stage__heads" role="row">
                <Show when={named()}>
                  <span aria-hidden="true">App</span>
                </Show>
                <span role="columnheader" class="lane__line">Last minute</span>
                <span role="columnheader">Down</span>
                <span role="columnheader">Up</span>
                <span role="columnheader">Used today</span>
                <span role="columnheader" class="unseen">Block</span>
                <span role="columnheader" class="unseen">App</span>
              </div>
            </Show>
            <For each={apps()}>
              {(app, i) => (
                <Row
                  app={app}
                  name={nameOf().get(app) ?? ""}
                  i={i()}
                  cut={i() < fallen()}
                  table={table()}
                  pointed={onWater() === app}
                  told={iconsOnly() && !table() && onBank() === app && dragged() === null}
                  onPoint={(on) => setOnBank((was) => (on ? app : was === app ? null : was))}
                  rate={rates().get(app) ?? { down_bps: 0, up_bps: 0 }}
                  stream={streams().get(app)}
                  today={usedToday().get(app) ?? null}
                />
              )}
            </For>
          </div>
          <Show when={more() > 0}>
            <button
              type="button"
              class="link stage__more onland"
              style={{ "--shown": apps().length }}
              aria-label={`Show ${more()} more apps`}
              inert={covered()}
              onClick={() => changeLook({ picture: "table" })}
            >
              {iconsOnly() ? `+${more()}` : `and ${more()} more`}
            </button>
          </Show>
        </div>
      </div>

      <div class="now__foot">
        <Facts today={today.data()} />
        <CutOff />
      </div>
    </div>
  );
}

/** Whether the names beside the gates are out of sight, so that the picture has to say them. */
const named = () => iconsOnly() || covered();

const sizes = (r: ReturnType<typeof layRows>) => ({
  "--first": `${r.first}px`,
  "--row": `${r.height}px`,
  "--open": `${r.open}px`,
  "--plate": `${r.plate}px`,
});

interface RowProps {
  app: string;
  name: string;
  i: number;
  cut: boolean;
  table: boolean;
  pointed: boolean;
  /** Its name and numbers are said beside the gate, as the bank has no room for them. */
  told: boolean;
  onPoint: (on: boolean) => void;
  rate: { down_bps: number; up_bps: number };
  stream: Stream | undefined;
  today: number | null;
}

function Row(props: RowProps) {
  const gate = () => gateFor(props.app, props.cut);
  /** The direction that matters for this app, by the time in sight, so that it does not flip each second. */
  const way = createMemo(() => {
    const s = props.stream;
    if (!s) return props.rate.up_bps > props.rate.down_bps ? "up" : "down";
    const sum = (values: number[]) => values.slice(-SPAN_S).reduce((n, v) => n + v, 0);
    return sum(s.up) > sum(s.down) ? "up" : "down";
  });
  const noteId = createUniqueId();
  const nameId = createUniqueId();
  const cell = () => (props.table ? "cell" : undefined);
  const silent = () => props.rate.down_bps + props.rate.up_bps === 0;
  return (
    <div
      class="lane"
      classList={{ "lane--pointed": props.pointed, "lane--silent": silent(), "lane--open": opened()?.app === props.app }}
      role={props.table ? "row" : "listitem"}
      style={{ "--i": props.i }}
      onPointerEnter={() => props.onPoint(true)}
      onPointerLeave={() => props.onPoint(false)}
      onFocusIn={(e) => e.target.matches(":focus-visible") && props.onPoint(true)}
      onFocusOut={() => props.onPoint(false)}
    >
      <div class="lane__app onland" role={props.table ? "rowheader" : undefined} inert={covered()}>
        <AppIcon app={props.app} name={props.name} />
        <span class="lane__words">
          <span class="lane__name" id={nameId}>{props.name}</span>
          <Show when={gate().note}>
            <span class="lane__note" id={noteId}>{gate().note}</span>
          </Show>
        </span>
        <Show when={!(gate().on && silent())}>
          <Rate bps={way() === "up" ? props.rate.up_bps : props.rate.down_bps} way={way()} />
        </Show>
        <Show when={props.app !== ""}>
          <button type="button" class="lane__open" aria-labelledby={nameId} title={props.app} onClick={() => openApp(props.app, props.name)} />
        </Show>
      </div>
      <div class="lane__gate" role={cell()}>
        <Gate app={props.app} name={props.name} cut={props.cut} describedBy={gate().note ? noteId : undefined} />
        <Show when={props.told}>
          <div class="gate__says lane__flag" aria-hidden="true">
            <span class="lane__name">{props.name}</span>
            <span class="lane__note">{gate().note}</span>
            <Rate bps={props.rate.down_bps} way="down" />
            <Rate bps={props.rate.up_bps} way="up" />
          </div>
        </Show>
      </div>
      <Show when={props.table}>
        <div class="lane__cells" role="none">
          <Show when={named()}>
            <span class="lane__name" aria-hidden="true">{props.name}</span>
          </Show>
          <span role="cell" class="lane__line"><Line stream={props.stream} /></span>
          <span role="cell"><Rate bps={props.rate.down_bps} /></span>
          <span role="cell"><Rate bps={props.rate.up_bps} /></span>
          <span role="cell" class="flow">{props.today === null ? "" : formatBytes(props.today)}</span>
        </div>
      </Show>
    </div>
  );
}

const LINE = { width: 240, height: 28 };

/** An app's last minute, small. Both directions share one scale. */
function Line(props: { stream: Stream | undefined }) {
  const last = (values: number[] | undefined) => values?.slice(-LINE_S) ?? [];
  const peak = () => Math.max(0, ...last(props.stream?.down), ...last(props.stream?.up));
  const path = (values: number[] | undefined) => sparkLine(last(values), LINE_S, LINE, peak());
  return (
    <svg class="line" viewBox={`0 -1 ${LINE.width} ${LINE.height + 2}`} preserveAspectRatio="none" aria-hidden="true">
      <path class="line__down" d={path(props.stream?.down)} />
      <path class="line__up" d={path(props.stream?.up)} />
    </svg>
  );
}
