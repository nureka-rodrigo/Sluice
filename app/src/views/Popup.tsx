// The quick popup from the tray icon: rates now and the three busiest apps.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { createSignal, For, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { formatRate } from "../format";
import { lockdownText } from "../limits";
import { lockdown, refreshLimits } from "../limitsStore";
import { avatarLetter, topApps } from "../live";
import { planOutlook } from "../plan";
import { planStatus, readPlanStatus } from "../planStore";
import { popupTotals, popupWords } from "../popup";
import { rateUnit } from "../rateUnitStore";
import type { AppStat, DaemonStatus, Snapshot } from "../types";

export default function Popup() {
  const [status, setStatus] = createSignal<DaemonStatus | null>(null);
  // `null` until the service has sent a second of traffic: none yet is not no traffic.
  const [apps, setApps] = createSignal<AppStat[] | null>(null);
  const totals = () => popupTotals(apps() ?? []);
  const rate = (bytes: number) => formatRate(bytes, rateUnit());
  const open = () => void invoke("open_main_window").then(() => invoke("close_popup"));

  onMount(() => {
    // The popup is built anew each time it opens, so one read is enough.
    void readPlanStatus(true);
    void refreshLimits();
    const listening: Promise<UnlistenFn>[] = [
      listen<DaemonStatus>("daemon-status", (e) => {
        setStatus(e.payload);
        if (e.payload.state !== "connected") setApps(null);
        else void refreshLimits();
      }),
      listen<Snapshot>("snapshot", (e) => setApps(e.payload.apps)),
    ];
    // Only if no event has said yet.
    invoke<DaemonStatus>("daemon_status").then((s) => status() === null && setStatus(s), () => {});
    const escape = (e: KeyboardEvent) => e.key === "Escape" && void invoke("close_popup");
    window.addEventListener("keydown", escape);
    onCleanup(() => {
      window.removeEventListener("keydown", escape);
      for (const l of listening) l.then((unlisten) => unlisten(), () => {});
    });
  });

  return (
    <main class="popup" aria-label="Sluice">
      <Switch>
        <Match when={status() === null || (status()?.state === "connected" && apps() === null)}>
          <p class="popup__note">Connecting to the Sluice service.</p>
        </Match>
        <Match when={status()?.state !== "connected"}>
          <p class="popup__note" role="status">{popupWords(status()!)}</p>
        </Match>
        <Match when={true}>
          <dl class="popup__rates">
            <div class="popup__rate popup__rate--down">
              <dt>Download</dt>
              <dd>{rate(totals().down)}</dd>
            </div>
            <div class="popup__rate popup__rate--up">
              <dt>Upload</dt>
              <dd>{rate(totals().up)}</dd>
            </div>
          </dl>
          <ul class="popup__apps">
            <For each={topApps(apps() ?? [], 3)} fallback={<li class="popup__note">No app is using the network.</li>}>
              {(a) => (
                <li class="popup__app">
                  <span class="avatar" aria-hidden="true">{avatarLetter(a.name)}</span>
                  <span class="popup__name">{a.name}</span>
                  <span class="popup__speeds">
                    <span class="popup__down">↓ {rate(a.rate.down_bps)}</span>
                    <span class="popup__up">↑ {rate(a.rate.up_bps)}</span>
                  </span>
                </li>
              )}
            </For>
          </ul>
        </Match>
      </Switch>
      <Show when={lockdownText(lockdown())}>{(text) => <p class="popup__note" role="status">{text()}</p>}</Show>
      <Show when={planStatus()}>{(p) => <p class="popup__note">{planOutlook(p())}</p>}</Show>
      <button type="button" class="btn btn--tonal popup__open" onClick={open}>Open Sluice</button>
    </main>
  );
}
