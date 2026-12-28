// What the network is doing now: a picture of the last minute, and beside it the apps with their gates.
import { createMemo, lazy, Show } from "solid-js";
import Bed from "../Bed";
import CutOff from "../CutOff";
import Facts from "../Facts";
import { cutOff } from "../gateStore";
import { headline, hold, resting, type Held } from "../headline";
import { todayQuery } from "../historyData";
import { withLimited } from "../limits";
import { limits } from "../limitsStore";
import { connected, refills, snap, status, water } from "../liveStore";
import News from "../News";
import { appsText, createNow, found, newest } from "../nowApps";
import NowRow from "../NowRow";
import PictureChoice from "../PictureChoice";
import { moved } from "../picture/streams";
import { tableRows } from "../picture/table";
import { covered, iconsOnly, openApp, query } from "../place";
import Primer from "../Primer";
import Rate from "../Rate";
import { service } from "../serviceStore";
import Stage, { table } from "../Stage";
import { createHistory } from "../useHistory";

const NowMap = lazy(() => import("../map/NowMap"));

/** The headline speaks of these last seconds, in which this many bytes are nothing. */
const RECENT_S = 10;
const QUIET = 20_000;

export default function Now() {
  const { streams, rates, sums, scene, onNetwork, claims } = createNow();
  const today = createHistory(() => (connected() ? { key: "today", build: todayQuery } : null));

  const list = createMemo(() => {
    if (!table()) return [];
    const used = today.data();
    return tableRows(claims(), found(withLimited(snap().apps, limits())), used && found(used.apps));
  });
  const usedToday = createMemo(() => new Map(list().map((r) => [r.app, r.today])));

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
    return table() ? `${shown} apps` : appsText(onNetwork().length);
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
        <div class="view__land onland" inert={covered() || iconsOnly()}>
          <News />
        </div>
      </div>

      <Stage
        scene={scene()}
        map={(at) => <NowMap at={at} />}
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
          <NowRow spot={spot} rate={rates().get(spot.key)} stream={streams().get(spot.key)} today={usedToday().get(spot.key)} onOpen={openApp} />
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
