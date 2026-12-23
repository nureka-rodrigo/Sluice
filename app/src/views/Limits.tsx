// Every limit in one list. Each row ends at its app's gate in the wall, and shows where that gate
// stands through the day.
import { createMemo, createUniqueId, For, Show } from "solid-js";
import AppIcon from "../AppIcon";
import Bed, { BedNote } from "../Bed";
import { createClock } from "../clock";
import CutOff from "../CutOff";
import { filterApps } from "../filter";
import { alongRows } from "../focus";
import { formatBytes } from "../format";
import Gate from "../Gate";
import { NewAppIcon, ShieldIcon } from "../icons";
import { depthOf, SHUT } from "../gateRules";
import { cutOff, gateFor } from "../gateStore";
import { resting } from "../headline";
import { trafficQuery } from "../historyData";
import { amountText, DAY, holdsText, hoursToday, limitsTitle, minuteOf, notLimited, stateText } from "../limitRows";
import { blockNewHelper, limitOf, limitsNote, onOff, promptHelper, STOPPED_NOTE } from "../limits";
import { changeLimit, hasRules, limits, pending } from "../limitsStore";
import { connected, snap, status } from "../liveStore";
import { plainName } from "../names";
import { finding, opened, openApp, query, setFinding, setQuery, startFind } from "../place";
import Profiles from "../Profiles";
import { rateUnit } from "../rateUnitStore";
import { service } from "../serviceStore";
import { SETTINGS } from "../settingList";
import Split, { Pane, Sign } from "../Split";
import Toggle from "../Toggle";
import type { LimitStatus } from "../types";
import { createTraffic } from "../useHistory";

const TICK_MS = 10_000;
const PAST_EVERY_MS = 60_000;
/** Apps without a limit that are listed at once. Typing narrows them. */
const OTHERS = 80;
const HOURS = [0, 6, 12, 18, 24];

type Named = { app: string; name: string };
const NOBODY: ReadonlyMap<string, Named> = new Map();

export default function Limits() {
  const now = createClock(TICK_MS);

  const ready = () => connected() && limits() !== null;
  const rules = () => limits()?.rules ?? [];
  const looking = () => ready() && (finding() || query().trim() !== "");

  // An app whose limit was taken off stays until the screen is left, as its gate was only just moved.
  // While an app is looked for, one that is given a limit stays where it was found.
  const held = createMemo<ReadonlyMap<string, Named>>(
    (was) => (limits() === null || (looking() && was !== NOBODY) ? was : new Map([...was, ...rules().map((r) => [r.app, r] as const)])),
    NOBODY,
  );
  const listed = createMemo(() =>
    filterApps([...held().values()].map((a) => ({ app: a.app, name: plainName(a.app, a.name) })), query()).sort((a, b) => a.name.localeCompare(b.name)),
  );
  const past = createTraffic(
    () => (looking() ? { key: "30d", build: (at) => trafficQuery("30d", at) } : null),
    () => PAST_EVERY_MS,
  );
  const others = createMemo(() => {
    if (!looking()) return [];
    const all = notLimited(snap().apps, past.data()?.apps ?? [], new Set(held().keys()));
    return filterApps(all.map((a) => ({ ...a, name: plainName(a.app, a.name) })), query());
  });
  const usedBy = createMemo(() => new Map(others().map((a) => [a.app, a.bytes])));
  const nameOf = createMemo(() => new Map([...listed(), ...others()].map((a) => [a.app, a.name])));

  const title = () => {
    if (status() === null) return "";
    if (!connected()) return resting(service());
    if (cutOff()) return "Everything is cut off";
    return limits() === null ? "" : limitsTitle(rules());
  };
  const under = () => (ready() ? (cutOff() ? limitsTitle(rules()) : limitsNote(limits())) : null);
  const set = (kind: "block_new" | "prompt") => (on: boolean) => void changeLimit({ kind, on }, "");
  const done = () => {
    setQuery("");
    setFinding(false);
  };

  return (
    <Split
      gates
      title={title()}
      under={<span class="limits__under">{under()}</span>}
      foot={<CutOff />}
      bank={
        <>
          <Pane setting="block_new">
            <Sign icon={NewAppIcon} name={SETTINGS.block_new.label} says={onOff(limits()?.block_new)} />
            <Toggle
              label={SETTINGS.block_new.label}
              note={blockNewHelper(limits()?.block_new_from)}
              checked={limits()?.block_new === true}
              disabled={limits() === null || pending() !== null}
              onChange={set("block_new")}
            />
          </Pane>
          <Profiles />
          <Pane setting="prompt">
            <Sign icon={ShieldIcon} name={SETTINGS.prompt.label} says={onOff(limits()?.prompt)} />
            <Toggle
              label={SETTINGS.prompt.label}
              note={promptHelper(limits()?.prompt ?? true)}
              checked={limits()?.prompt ?? true}
              disabled={limits() === null || pending() !== null}
              onChange={set("prompt")}
            />
          </Pane>
        </>
      }
    >
      <Show when={ready()} fallback={<Bed also={hasRules() ? STOPPED_NOTE : undefined} />}>
        <div class="limits" onKeyDown={alongRows}>
          <Show when={listed().length > 0}>
            <div class="limits__heads" aria-hidden="true">
              <span class="limits__scale">
                <For each={HOURS}>{(h) => <span style={{ left: share(h * 60) }}>{h}</span>}</For>
              </span>
            </div>
            <div role="list" aria-label="Limits">
              <For each={listed().map((a) => a.app)}>{(app) => <Row app={app} name={nameOf().get(app) ?? ""} now={now()} />}</For>
            </div>
          </Show>
          <Show
            when={looking()}
            fallback={
              <Show
                when={held().size > 0}
                fallback={
                  <BedNote text="No app is limited. Every app has a gate in the wall. Click it to block the app, or drag it down to cap its uploads.">
                    <button type="button" class="do do--main" onClick={startFind}>
                      Choose an app
                    </button>
                  </BedNote>
                }
              >
                <button type="button" class="do" onClick={startFind}>
                  Limit another app
                </button>
              </Show>
            }
          >
            <div class="limits__others">
              <h2 class="limits__title">{others().length > 0 || listed().length > 0 ? "Not limited" : "No app matches"}</h2>
              <button type="button" class="do" onClick={done}>
                Done
              </button>
            </div>
            <div role="list" aria-label="Not limited">
              <For each={others().slice(0, OTHERS).map((a) => a.app)}>
                {(app) => <Row app={app} name={nameOf().get(app) ?? ""} now={now()} used={usedBy().get(app)} />}
              </For>
            </div>
            <Show when={others().length > OTHERS}>
              <p class="note limits__rest">and {others().length - OTHERS} more. Type a name to find one.</p>
            </Show>
          </Show>
        </div>
      </Show>
    </Split>
  );
}

const share = (minutes: number) => `${(minutes / DAY) * 100}%`;

function Row(props: { app: string; name: string; now: Date; used?: number }) {
  const says = createUniqueId();
  const rule = createMemo(() => limitOf(limits(), props.app));
  const why = () => (rule()?.blocked ? limits()?.problem : limits()?.cap_problem) ?? null;
  const past = () => (props.used ? `${formatBytes(props.used)} in the last 30 days` : "No limit");
  return (
    <div class="limits__row" classList={{ "limits__row--open": opened()?.app === props.app }} role="listitem">
      <div class="limits__on">
        <div class="limits__who">
          <AppIcon app={props.app} name={props.name} />
          <span class="limits__words">
            <button type="button" class="limits__name" title={props.app} onClick={() => openApp(props.app, props.name)}>
              {props.name}
            </button>
            <span class="limits__holds">{rule() ? holdsText(rule()!, rateUnit()) : past()}</span>
          </span>
        </div>
        <Show when={rule()}>
          {(r) => (
            <div class="limits__when">
              <Today rule={r()} now={props.now} broken={gateFor(props.app, false).broken} />
              <p class="limits__state" id={says}>
                <span class="flow" classList={{ "limits__broken": gateFor(props.app, false).broken }}>{stateText(r(), why(), props.now)}</span>
                <Show when={amountText(r())}>
                  {(a) => (
                    <span class="limits__amount">
                      <span class="gauge" aria-hidden="true"><i style={{ width: `${a().share * 100}%` }} /></span>
                      <span class="flow">{a().text}</span>
                    </span>
                  )}
                </Show>
              </p>
            </div>
          )}
        </Show>
      </div>
      <div class="lane__gate">
        <Gate app={props.app} name={props.name} describedBy={rule() ? says : undefined} />
      </div>
    </div>
  );
}

/** Where the gate stands from midnight to midnight. What is behind us is pale, as the limit may be younger. */
function Today(props: { rule: LimitStatus; now: Date; broken: boolean }) {
  const depth = () => (props.rule.blocked ? SHUT : depthOf(props.rule.up_bps ?? 0));
  /** Its amount is not used up yet, and may never be. */
  const unsure = () => !!props.rule.quota && (props.rule.used ?? 0) < props.rule.quota.bytes;
  return (
    <span class="today" classList={{ "today--unsure": unsure(), "today--broken": props.broken }} aria-hidden="true">
      <For each={hoursToday(props.rule.schedule, props.now)}>
        {(h) => <i class="today__held" style={{ left: share(h.from), width: share(h.to - h.from), "--depth": depth() }} />}
      </For>
      <i class="today__past" style={{ width: share(minuteOf(props.now)) }} />
    </span>
  );
}
