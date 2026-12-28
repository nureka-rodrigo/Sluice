// What Sluice noticed, by day.
import { invoke } from "@tauri-apps/api/core";
import { createEffect, createMemo, createResource, createSignal, For, onCleanup, Show, type JSX } from "solid-js";
import { alertTitle, mutedName } from "../alerts";
import { alerts, clearAlerts, ignoreAlert, muteApp, muted, news, seeAll, unmuteProgram } from "../alertsStore";
import AppIcon from "../AppIcon";
import { BedNote } from "../Bed";
import { createClock } from "../clock";
import { alongRows, giveFocus } from "../focus";
import { formatClock } from "../format";
import { canChange, limitNow, moveTo } from "../gateStore";
import { CloseIcon, GlobeIcon, LogIcon, MoreIcon, NewAppIcon, SilencedIcon, UploadIcon, WarningIcon, WifiIcon } from "../icons";
import { limitable, limitOf } from "../limits";
import { limits } from "../limitsStore";
import { byDay, kindCounts, LOG_KINDS, logTitle, pickAlerts, wordsOf, type LogKind } from "../logDays";
import Picks from "../Picks";
import { openApp, query, setQuery, showSetting } from "../place";
import { PLATFORM } from "../platform";
import Question from "../Question";
import { createReach } from "../reach";
import Split, { Pane, Sign } from "../Split";
import type { Alert, LimitStatus, Publisher } from "../types";

const KIND_ICONS: Record<LogKind, typeof GlobeIcon> = {
  all: LogIcon,
  apps: NewAppIcon,
  uploads: UploadIcon,
  network: GlobeIcon,
  devices: WifiIcon,
};

export default function Log() {
  const [kind, setKind] = createSignal<LogKind>("all");
  const [ask, setAsk] = createSignal(false);
  const now = createClock(30_000);

  // All of them count as seen from here on. Those that were not are marked until the screen is left.
  const [fresh, setFresh] = createSignal<ReadonlySet<number>>(new Set());
  createEffect(() => {
    const unseen = news();
    if (unseen.length === 0) return;
    setFresh((was) => new Set([...was, ...unseen.map((a) => a.id)]));
    seeAll();
  });
  const newOnes = () => alerts().filter((a) => fresh().has(a.id)).length;

  // Counts the times the window came to the front.
  const [looks, setLooks] = createSignal(0);
  const look = () => setLooks((n) => n + 1);
  window.addEventListener("focus", look);
  onCleanup(() => window.removeEventListener("focus", look));

  const ruleOf = (a: Alert) => limitOf(limits(), a.app);
  const picked = createMemo(() => pickAlerts(alerts(), kind(), query()));
  const counts = createMemo(() => kindCounts(alerts(), query()));
  const reach = createReach(40, ".log__one");
  const days = createMemo(() => new Map(byDay(picked().slice(0, reach.built()), now()).map((d) => [d.key, d])));

  let list!: HTMLDivElement;
  /** Does what takes a row away, and gives the focus to the one that takes its place. */
  const away = async (e: MouseEvent, action: () => Promise<void>) => {
    const rows = () => [...list.querySelectorAll<HTMLElement>(".log__one")];
    const at = rows().indexOf((e.currentTarget as HTMLElement).closest<HTMLElement>(".log__one")!);
    await action();
    const left = rows();
    giveFocus(left[Math.min(at, left.length - 1)]?.querySelector<HTMLElement>(".log__remove") ?? list);
  };
  const showAll = () => {
    setKind("all");
    setQuery("");
  };

  return (
    <Split
      long
      title={logTitle(alerts().length, newOnes())}
      onScroll={reach.onScroll}
      bank={
        <>
          <Pane>
            <Picks name="kind" label="Show" options={LOG_KINDS.map((k) => ({ ...k, icon: KIND_ICONS[k.value], count: counts()[k.value] }))} value={kind()} onPick={setKind} />
          </Pane>
          <Show when={muted().length > 0}>
            <Pane title="Silenced">
              <Sign icon={SilencedIcon} name="Silenced" says={String(muted().length)} />
              <p class="note">Sluice does not warn about uploads of these programs.</p>
              <ul class="silenced">
                <For each={muted()}>
                  {(program) => (
                    <li class="silenced__one">
                      <span class="silenced__name" title={program}>{mutedName(program)}</span>
                      <button type="button" class="link" aria-label={`Warn again about ${mutedName(program)}`} onClick={() => void unmuteProgram(program)}>
                        Warn again
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </Pane>
          </Show>
          <Pane>
            <Sign icon={MoreIcon} name="More" />
            <p class="note">Alerts stay here for 31 days, whether or not {PLATFORM.desktop} shows them.</p>
            <button type="button" class="link" onClick={() => showSetting("notifications")}>
              Choose what {PLATFORM.desktop} shows
            </button>
            <Show when={alerts().length > 0}>
              <button type="button" class="do" aria-haspopup="dialog" onClick={() => setAsk(true)}>
                Clear the log
              </button>
            </Show>
          </Pane>
          <Question open={ask()} title="Clear the log?" yes="Clear the log" onYes={() => void clearAlerts()} onClose={() => setAsk(false)}>
            <p>All {alerts().length} alerts are gone for good. Your limits stay as they are.</p>
          </Question>
        </>
      }
    >
      <Show
        when={picked().length > 0}
        fallback={
          <Show
            when={alerts().length > 0}
            fallback={
              <BedNote text="Nothing yet. Sluice notes here when a program goes online for the first time, when one uploads far more than it usually does, and when your network settings change." />
            }
          >
            <BedNote text={query().trim() ? `No alert matches “${query().trim()}”.` : "There are none of this kind."}>
              <button type="button" class="do" onClick={showAll}>
                Show all alerts
              </button>
            </BedNote>
          </Show>
        }
      >
        <div class="log" ref={list} tabindex={-1} onKeyDown={alongRows}>
          <For each={[...days().keys()]}>
            {(key) => (
              <section>
                <h2 class="log__title">{days().get(key)?.title}</h2>
                <ul class="log__list">
                  <For each={days().get(key)?.alerts}>
                    {(a) => <Entry alert={a} fresh={fresh().has(a.id)} rule={ruleOf(a)} looks={looks()} away={away} />}
                  </For>
                </ul>
              </section>
            )}
          </For>
        </div>
      </Show>
    </Split>
  );
}

interface EntryProps {
  alert: Alert;
  fresh: boolean;
  rule: LimitStatus | undefined;
  looks: number;
  away: (e: MouseEvent, action: () => Promise<void>) => Promise<void>;
}

function Entry(props: EntryProps) {
  const a = props.alert;
  const held = () => props.rule?.for_new === true && props.rule.active;
  const words = createMemo(() => wordsOf(a, held()));
  const blocked = () => props.rule?.blocked === true;
  // Only the file of a new program is worth a look, as the others are known. It is looked at again when
  // the window comes back, as one that was half written may be done by then.
  const [signature] = createResource(
    () => (a.kind === "new_app" ? { looks: props.looks } : false),
    () => invoke<Publisher>("app_signature", { app: a.app }).then((p) => p.note).catch(() => null),
  );
  const block = (on: boolean) => {
    void moveTo(a.app, a.name, { ...limitNow(a.app), blocked: on });
  };
  const state = (): JSX.Element => (props.rule?.active ? "Blocked now." : props.rule?.waiting ? "A block is set, and waits for its time." : "A block is set, but is not in effect.");

  return (
    <li class="log__one" classList={{ "log__one--new": props.fresh }}>
      <span class="flow log__when">{formatClock(a.at * 1000)}</span>
      <i class="log__mark" aria-hidden="true" />
      <Show when={a.app} fallback={<span class="log__sign">{a.kind === "new_device" ? <WifiIcon size={22} /> : <GlobeIcon size={22} />}</span>}>
        <AppIcon app={a.app} name={words().name ?? a.name} />
      </Show>
      <div class="log__words">
        <h3 class="log__what">
          <Show when={props.fresh}><span class="unseen">New. </span></Show>
          {alertTitle(a)}
        </h3>
        <p class="log__text">
          <Show when={words().name}>
            {(name) => (
              <button type="button" class="log__app" title={a.app} onClick={() => openApp(a.app, a.name)}>
                {name()}
              </button>
            )}
          </Show>
          {words().rest}
          <Show when={blocked() && !held()}> {state()}</Show>
        </p>
        <Show when={signature.latest}>
          {(note) => (
            <p class="log__warn">
              <WarningIcon size={17} />
              {note()}
            </p>
          )}
        </Show>
        <Show when={a.kind === "unusual_upload"}>
          <button type="button" class="link" aria-label={`Do not warn about this app, ${words().name}`} onClick={(e) => void props.away(e, () => muteApp(a.app))}>
            Do not warn about this app
          </button>
        </Show>
      </div>
      <div class="log__acts">
        <Show when={limitable(a.app)}>
          <button type="button" class="do" aria-label={`${blocked() ? "Unblock" : "Block"} ${words().name}`} disabled={!canChange()} onClick={() => block(!blocked())}>
            {blocked() ? "Unblock" : "Block"}
          </button>
        </Show>
        <button
          type="button"
          class="plain log__remove"
          title="Remove from the log"
          aria-label={`Remove from the log: ${words().name ?? ""}${words().rest}`}
          onClick={(e) => void props.away(e, () => ignoreAlert(a.id))}
        >
          <CloseIcon size={18} />
        </button>
      </div>
    </li>
  );
}
