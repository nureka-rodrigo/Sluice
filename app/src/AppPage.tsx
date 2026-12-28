// The page of one app. It lies on the bank, so that the app's stream and its gate stay in sight.
import { invoke } from "@tauri-apps/api/core";
import { createMemo, createResource, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import { alerts } from "./alertsStore";
import { alertText, alertTitle, alertWhen } from "./alerts";
import AppIcon from "./AppIcon";
import { openOf, shownPort, stateLabel } from "./connections";
import { followConnections } from "./connectionsStore";
import { formatBytes } from "./format";
import { gateFor } from "./gateStore";
import { midnight, monthQuery, NO_FILTER, refreshMs, todayQuery, totals, windowQuery } from "./historyData";
import { byDay, chips, part, range, showTime, timeQuery, toggle } from "./historyStore";
import { periodText } from "./historyWords";
import { ChevronIcon, WarningIcon } from "./icons";
import LimitEditor, { createEdit } from "./LimitEditor";
import { limitable, whyNever } from "./limits";
import { limits } from "./limitsStore";
import { isListed } from "./lists";
import { blockList } from "./listsStore";
import { connected, snap } from "./liveStore";
import { plainName } from "./names";
import { closeApp, go, lookOpen, screen, setQuery } from "./place";
import { PLATFORM } from "./platform";
import Rate from "./Rate";
import { hostItems, markListed, type Chip } from "./trafficData";
import type { Connection, HistoryQuery, Publisher } from "./types";
import Usage from "./Usage";
import { createHistory, createTraffic } from "./useHistory";

/** Rows shown before a list only says how many more there are. */
const HOSTS = 6;
const OPEN = 4;
const ALERTS = 3;
const HOSTS_EVERY_MS = 10_000;

export default function AppPage(props: { app: string; name: string }) {
  const { app } = props;
  const name = plainName(app, props.name);
  const edit = createEdit(app, props.name);
  let page!: HTMLDivElement;
  let save: HTMLButtonElement | undefined;
  /** The buttons go away with what they did, and the focus must not go with them. */
  const stay = () => (save?.isConnected ? save : page).focus({ preventScroll: true });
  onMount(() => {
    page.focus({ preventScroll: true });
    // The gates and the picture stay in use, so Esc counts wherever the focus is.
    const escape = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || lookOpen() || document.querySelector("dialog[open]")) return;
      // First what was chosen and not saved, then the page.
      if (edit.changed()) edit.cancel();
      else closeApp();
    };
    window.addEventListener("keydown", escape);
    onCleanup(() => window.removeEventListener("keydown", escape));
    void blockList.load();
  });

  const [signature] = createResource(() => invoke<Publisher>("app_signature", { app }).catch(() => null));
  const rate = () => snap().apps.find((a) => a.app === app)?.rate ?? { down_bps: 0, up_bps: 0 };
  const used = (key: string, build: (now: Date) => HistoryQuery) => {
    const reading = createHistory(() => (connected() ? { key, build: (now) => ({ ...build(now), app }) } : null));
    return () => {
      const reply = reading.data();
      if (reply === null) return null;
      const { up, down } = totals(reply);
      return formatBytes(up + down);
    };
  };
  const today = used("today", todayQuery);
  const month = used("month", monthQuery);

  // On History it is about the time on show there.
  const past = () => screen() === "history";
  const only = { ...NO_FILTER, apps: [app] };
  const talk = createTraffic(
    () => {
      if (!connected()) return null;
      if (!past()) return { key: "today", build: (now) => windowQuery(midnight(now), null, now, only) };
      const [id, of] = [range(), part()];
      return { key: JSON.stringify([id, of]), build: (now) => timeQuery(id, of, now, only) };
    },
    () => (past() ? refreshMs(Infinity) : HOSTS_EVERY_MS),
  );
  const when = () => (past() ? periodText(range(), part(), byDay(range()), new Date()) : "today");
  const chip: Chip = { dim: "app", key: app, label: name };
  const alone = () => chips().some((c) => c.dim === "app" && c.key === app);
  const hosts = createMemo(() => {
    const items = hostItems(talk.data() ?? { hosts: [] })
      .filter((h) => h.up + h.down > 0)
      .map((h) => ({ ...h, sub: "" }));
    const bad = blockList.state().data;
    return bad ? markListed(items, (host) => isListed(bad, host)) : items;
  });

  const frame = followConnections();
  const open = createMemo(() => openOf(frame()?.rows ?? [], app));
  const showConnections = () => {
    go("connections");
    setQuery(props.name);
  };
  const told = createMemo(() => alerts().filter((a) => a.app === app));

  return (
    <div class="about onland" ref={page} role="dialog" aria-label={name} tabindex={-1} inert={lookOpen()}>
      <div class="about__head">
        <button type="button" class="about__back" onClick={closeApp}>
          <ChevronIcon size={20} />
          Back
        </button>
      </div>
      <div class="about__body">
        <div class="about__who">
          <AppIcon app={app} name={name} />
          <h2 class="about__name">{name}</h2>
          <Show when={signature()}>
            {(s) => (
              <Show when={s().note} fallback={<Show when={s().by}><p class="about__by">{PLATFORM.madeBy(s().by!)}</p></Show>}>
                <p class="about__by about__by--warn">
                  <WarningIcon size={17} />
                  {s().note}
                </p>
              </Show>
            )}
          </Show>
          <Show when={app.includes("\\")}>
            <p class="about__path">
              {/* It may only break after a folder. */}
              <For each={app.split(/(?<=\\)/)}>{(part) => <>{part}<wbr /></>}</For>
            </p>
          </Show>
        </div>

        <Show when={connected()}>
          <div class="about__now">
            <Rate bps={rate().down_bps} way="down" />
            <Rate bps={rate().up_bps} way="up" />
            <Fact what="Today" value={today()} />
            <Fact what="This month" value={month()} />
          </div>
          <Show
            when={past()}
            fallback={
              <button type="button" class="link about__past" onClick={() => (showTime(range(), null, [chip]), go("history"))}>
                Show its history
              </button>
            }
          >
            <button type="button" class="link about__past" onClick={() => toggle(chip)}>
              {alone() ? "Show the other apps again" : "Show only this app"}
            </button>
          </Show>
        </Show>

        <Part title="Limit" side={gateFor(app, false).note}>
          <Show when={limitable(app)} fallback={<p class="note">{whyNever(app)}</p>}>
            <Show when={limits() !== null} fallback={<p class="note">Limits can be changed once the Sluice service is running.</p>}>
              <LimitEditor edit={edit} />
            </Show>
          </Show>
        </Part>

        <Show when={connected()}>
          <Part title="Talked to" side={when()}>
            <Show when={hosts().length > 0} fallback={<p class="note">{talk.data() === null ? "\u00a0" : "Nothing yet."}</p>}>
              <Usage items={hosts().slice(0, HOSTS)} />
              <Show when={hosts().length > HOSTS}>
                <p class="note">and {hosts().length - HOSTS} more</p>
              </Show>
            </Show>
          </Part>
          <Part title="Open connections" side={open().length > 0 ? String(open().length) : null}>
            <Show when={open().length > 0} fallback={<p class="note">{frame() === null ? "\u00a0" : "None right now."}</p>}>
              <ul class="rows">
                <For each={open().slice(0, OPEN)}>
                  {(c) => (
                    <li class="rows__one">
                      <span class="rows__name" title={c.remote_ip ?? undefined}>{c.host ?? c.remote_ip}</span>
                      <span class="rows__sub">{portText(c)}</span>
                      <Show when={c.rate.down_bps + c.rate.up_bps > 0}>
                        <Rate bps={Math.max(c.rate.down_bps, c.rate.up_bps)} way={c.rate.up_bps > c.rate.down_bps ? "up" : "down"} />
                      </Show>
                    </li>
                  )}
                </For>
              </ul>
              <button type="button" class="link" onClick={showConnections}>
                {open().length > OPEN ? `Show all ${open().length}` : "Show them in Connections"}
              </button>
            </Show>
          </Part>
        </Show>

        <Show when={told().length > 0}>
          <Part title="Alerts">
            <ul class="rows">
              <For each={told().slice(0, ALERTS)}>
                {(a) => (
                  <li class="rows__one">
                    <span class="rows__name">{alertTitle(a)}</span>
                    <span class="rows__sub">{alertText(a)}</span>
                    <span class="flow rows__when">{alertWhen(a.at)}</span>
                  </li>
                )}
              </For>
            </ul>
            <button type="button" class="link" onClick={() => go("log")}>
              Show the log
            </button>
          </Part>
        </Show>
      </div>
      <Show when={edit.changed()}>
        <div class="about__save">
          <p class="about__will">{edit.will()}</p>
          <div class="about__acts">
            <button type="button" class="do" onClick={() => (edit.cancel(), stay())}>
              Cancel
            </button>
            <button type="button" class="do do--gate" ref={save} disabled={!edit.ready()} onClick={() => void edit.save().then(stay)}>
              Save
            </button>
          </div>
        </div>
      </Show>
    </div>
  );
}

/** "TCP 443", with the state when it is not simply open. */
function portText(c: Connection): string {
  const state = c.state === "established" || c.state === "open" ? "" : `, ${stateLabel(c.state).toLowerCase()}`;
  return `${c.transport.toUpperCase()} ${shownPort(c)}${state}`;
}

function Fact(props: { what: string; value: string | null }) {
  return (
    <span class="about__fact">
      <span class="about__what">{props.what}</span> <span class="flow">{props.value ?? ""}</span>
    </span>
  );
}

function Part(props: { title: string; side?: string | null; children: JSX.Element }) {
  return (
    <section class="part">
      <div class="part__head">
        <h3 class="part__title">{props.title}</h3>
        <Show when={props.side}>
          <span class="part__side">{props.side}</span>
        </Show>
      </div>
      {props.children}
    </section>
  );
}
