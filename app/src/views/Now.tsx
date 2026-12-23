// What the network is doing now: a picture of the last minute, and beside it the apps with their gates.
import { createMemo, Show } from "solid-js";
import Bed from "../Bed";
import CutOff from "../CutOff";
import Facts from "../Facts";
import { filterApps } from "../filter";
import { formatBytes } from "../format";
import { cutOff, gateFor } from "../gateStore";
import { headline, hold, resting, type Held } from "../headline";
import { todayQuery } from "../historyData";
import { withLimited } from "../limits";
import { limits } from "../limitsStore";
import { sumRates } from "../live";
import { connected, refills, snap, status, water } from "../liveStore";
import { plainName } from "../names";
import News from "../News";
import PictureChoice from "../PictureChoice";
import type { Claim } from "../picture/lanes";
import { liveScene } from "../picture/scene";
import { moved, type Stream } from "../picture/streams";
import { sparkLine, tableRows } from "../picture/table";
import { covered, iconsOnly, openApp, query } from "../place";
import Primer from "../Primer";
import Rate from "../Rate";
import { service } from "../serviceStore";
import Stage, { Lane, table, type Spot } from "../Stage";
import type { Rate as Speed } from "../types";
import { createHistory } from "../useHistory";

/** Seconds of the past on show. */
const SPAN_S = 75;
/** The headline speaks of these last seconds, in which this many bytes are nothing. */
const RECENT_S = 10;
const QUIET = 20_000;
/** Seconds in a line of the table. */
const LINE_S = 60;

export default function Now() {
  const today = createHistory(() => (connected() ? { key: "today", build: todayQuery } : null));

  const newest = () => water().at[water().at.length - 1] ?? 0;
  const streams = createMemo(() => new Map<string, Stream>(connected() ? water().streams.map((s) => [s.app, s]) : []));
  const rates = createMemo(() => new Map(snap().apps.map((a) => [a.app, a.rate])));
  const scene = createMemo(() => liveScene(water(), SPAN_S));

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
  const found = <T extends { app: string; name: string }>(apps: T[]) => filterApps(apps, query());
  const claims = createMemo(() => found(onNetwork()));
  const list = createMemo(() => {
    if (!table()) return [];
    const used = today.data();
    return tableRows(claims(), found(withLimited(snap().apps, limits())), used && found(used.apps));
  });
  const usedToday = createMemo(() => new Map(list().map((r) => [r.app, r.today])));

  const sums = createMemo(() => sumRates(snap().apps));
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
  /** Before the first setup there is one thing to do, and nothing to look at. */
  const unset = () => service() === "not_installed" && !connected();
  const count = () => {
    if (!connected()) return "";
    const shown = table() ? list().length : claims().length;
    if (query().trim() !== "") return shown === 0 ? "No app matches" : `${shown} found`;
    if (table()) return `${shown} apps`;
    const all = onNetwork().length;
    return `${all} ${all === 1 ? "app" : "apps"} on the network`;
  };

  return (
    <div class="view" classList={{ "view--unset": unset() }}>
      <div class="view__head">
        <div class="view__sea">
          <div class="view__words">
            <h1 class="view__title">{title() || "\u00a0"}</h1>
            <p class="view__totals">
              <Show when={connected()}>
                <Rate bps={sums().down_bps} way="down" />
                <Rate bps={sums().up_bps} way="up" />
              </Show>
            </p>
          </div>
          <Show when={!unset()}>
            <PictureChoice />
          </Show>
        </div>
        <div class="view__land onland" inert={covered()}>
          <Show when={!iconsOnly()}>
            <News />
          </Show>
        </div>
      </div>

      <Stage
        scene={scene()}
        label="Apps"
        gates
        claims={claims()}
        set={`${refills()} ${query()}`}
        all={list()}
        heads={["Last minute", "Down", "Up", "Used today"]}
        count={count()}
        over={<Bed promise={unset() ? "What it counts stays on this PC." : undefined} />}
        onPick={(app) => app !== null && openApp(app, streams().get(app)?.name ?? "")}
      >
        {(spot) => (
          <Row
            spot={spot}
            rate={rates().get(spot.key) ?? { down_bps: 0, up_bps: 0 }}
            stream={streams().get(spot.key)}
            today={usedToday().get(spot.key) ?? null}
          />
        )}
      </Stage>

      <div class="view__foot">
        <div>
          <Show when={!unset()}>
            <Facts today={today.data()} />
          </Show>
        </div>
        <CutOff />
      </div>
      <Show when={unset() && !covered() && !iconsOnly()}>
        <Primer />
      </Show>
    </div>
  );
}

function Row(props: { spot: Spot; rate: Speed; stream: Stream | undefined; today: number | null }) {
  const { spot } = props;
  /** The direction that matters for this app, by the time in sight, so that it does not flip each second. */
  const way = createMemo(() => {
    const s = props.stream;
    if (!s) return props.rate.up_bps > props.rate.down_bps ? "up" : "down";
    const sum = (values: number[]) => values.slice(-SPAN_S).reduce((n, v) => n + v, 0);
    return sum(s.up) > sum(s.down) ? "up" : "down";
  });
  const silent = () => props.rate.down_bps + props.rate.up_bps === 0;
  return (
    <Lane
      spot={spot}
      icon={spot.key}
      gate
      silent={silent()}
      title={spot.key}
      onOpen={spot.key === "" ? undefined : () => openApp(spot.key, spot.name())}
      figure={
        <Show when={!(gateFor(spot.key, spot.cut()).on && silent())}>
          <Rate bps={way() === "up" ? props.rate.up_bps : props.rate.down_bps} way={way()} />
        </Show>
      }
      figures={
        <>
          <Rate bps={props.rate.down_bps} way="down" />
          <Rate bps={props.rate.up_bps} way="up" />
        </>
      }
      cells={
        <>
          <span role="cell" class="lane__line"><Line stream={props.stream} /></span>
          <span role="cell"><Rate bps={props.rate.down_bps} /></span>
          <span role="cell"><Rate bps={props.rate.up_bps} /></span>
          <span role="cell" class="flow">{props.today === null ? "" : formatBytes(props.today)}</span>
        </>
      }
    />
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
