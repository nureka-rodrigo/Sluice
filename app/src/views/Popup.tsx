// The small window next to the clock: Now in small, with the apps that move the most.
import { invoke } from "@tauri-apps/api/core";
import { onCleanup, onMount, Show } from "solid-js";
import Bed from "../Bed";
import { CALL_KEY, writeCall, type Called } from "../call";
import CutOff, { CutOffQuestion } from "../CutOff";
import { formatBytes } from "../format";
import { todayQuery, totals } from "../historyData";
import { followLimits } from "../limitsStore";
import { connected, followService, refills } from "../liveStore";
import Message from "../Message";
import { appsText, createNow } from "../nowApps";
import NowRow from "../NowRow";
import { planStatus, readPlanStatus } from "../planStore";
import Rate from "../Rate";
import { followServiceState } from "../serviceStore";
import Stage from "../Stage";
import { createHistory } from "../useHistory";

/** Seconds of the past, as many as there is room for. */
const PAST_S = 40;

/** Goes on in the main window, at the page of an app if there is one to show. */
function open(at?: Called): void {
  try {
    if (at) localStorage.setItem(CALL_KEY, writeCall(at, Date.now()));
  } catch {
    // Then the window opens where it was.
  }
  void invoke("open_main_window").then(() => invoke("close_popup"));
}

export default function Popup() {
  followService();
  followServiceState(() => false);
  followLimits();
  const { streams, rates, sums, scene, claims } = createNow(PAST_S);
  const today = createHistory(() => (connected() && planStatus() === null ? { key: "today", build: todayQuery } : null));
  const used = () => {
    const reply = today.data();
    if (reply === null) return null;
    const { up, down } = totals(reply);
    return formatBytes(up + down);
  };

  onMount(() => {
    void readPlanStatus();
    // A question and a gate that is dragged take it for themselves.
    const escape = (e: KeyboardEvent) => e.key === "Escape" && !document.querySelector("dialog[open]") && void invoke("close_popup");
    window.addEventListener("keydown", escape);
    onCleanup(() => window.removeEventListener("keydown", escape));
  });

  return (
    <div class="win win--popup">
      <main class="view">
        <h1 class="unseen">Sluice</h1>
        <div class="view__head">
          <p class="pop__totals">
            <Show when={connected()}>
              <Rate bps={sums().down_bps} way="down" />
              <Rate bps={sums().up_bps} way="up" />
            </Show>
          </p>
          <div class="view__land onland">
            <button type="button" class="do pop__open" onClick={() => open()}>
              Open Sluice
            </button>
          </div>
        </div>
        <Stage
          scene={scene()}
          label="Apps"
          gates
          claims={claims()}
          set={`${refills()}`}
          all={[]}
          heads={[]}
          count={connected() ? appsText(claims().length) : ""}
          over={<Bed />}
          onPick={(app) => app && open({ app, name: streams().get(app)?.name ?? "" })}
          onMore={() => open()}
        >
          {(spot) => <NowRow spot={spot} rate={rates().get(spot.key)} stream={streams().get(spot.key)} onOpen={(app, name) => open({ app, name })} />}
        </Stage>
        <div class="view__foot">
          <p class="pop__used">
            <Show
              when={planStatus()}
              fallback={
                <Show when={used()}>
                  Used today <span class="flow">{used()}</span>
                </Show>
              }
            >
              {(plan) => (
                <>
                  Plan <span class="flow">{formatBytes(plan().up + plan().down)} of {formatBytes(plan().allowance)}</span>
                </>
              )}
            </Show>
          </p>
          <CutOff />
        </div>
      </main>
      <Message />
      <CutOffQuestion />
    </div>
  );
}
