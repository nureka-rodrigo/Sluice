import { createEffect, createMemo, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import AlertList from "./AlertList";
import { alerts, clearAlerts, seeAll, watchAlerts } from "./alertsStore";
import CapDialog from "./CapDialog";
import { filterApps } from "./filter";
import { icons, wantIcons } from "./iconStore";
import { withLimited } from "./limits";
import { limits, refreshLimits, setLimits } from "./limitsStore";
import { connected, followService, snap, water } from "./liveStore";
import { shown } from "./look/lookStore";
import { query, screen } from "./place";
import { act, busy, followServiceState, last, service } from "./serviceStore";
import Shell from "./Shell";
import { applyTheme } from "./theme";
import { setTheme } from "./themeStore";
import Apps from "./views/Apps";
import Connections from "./views/Connections";
import Now from "./views/Now";
import Settings from "./views/Settings";
import Traffic from "./views/Traffic";

/** How often the limits are read, so that a change made elsewhere shows. */
const LIMITS_EVERY_MS = 5000;

export default function App() {
  followService();
  followServiceState(() => screen() === "settings");
  onMount(() => onCleanup(watchAlerts()));
  createEffect(() => {
    if (!connected()) {
      setLimits(null);
      return;
    }
    void refreshLimits();
    const timer = setInterval(() => void refreshLimits(), LIMITS_EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });

  // The screens that are still the old ones take their colours from the old theme.
  createEffect(() => {
    applyTheme(shown().mode);
    setTheme(shown().mode);
  });

  return (
    <Shell>
      <Show when={screen() !== "now"} fallback={<Now />}>
        <div class="content old">
          <Switch>
            <Match when={screen() === "history"}>
              <Traffic query={query()} connected={connected()} inTauri icons={icons()} onApps={wantIcons} />
            </Match>
            <Match when={screen() === "connections"}>
              <Connections query={query()} connected={connected()} inTauri icons={icons()} onRows={wantIcons} />
            </Match>
            <Match when={screen() === "limits"}>
              <OldLimits />
            </Match>
            <Match when={screen() === "log"}>
              <OldLog />
            </Match>
            <Match when={screen() === "settings"}>
              <Settings service={service()} busy={busy()} last={last()} inTauri onAction={(action, shown) => void act(action, shown)} />
            </Match>
          </Switch>
        </div>
      </Show>
      <CapDialog />
    </Shell>
  );
}

function OldLimits() {
  const apps = createMemo(() => filterApps(withLimited(snap().apps, limits()), query()));
  const spark = createMemo(() => new Map(water().streams.map((s) => [s.app, s.up.slice(-60).map((up, i) => up + s.down.slice(-60)[i])])));
  return <Apps apps={apps()} query={query()} connected={connected()} icons={icons()} spark={spark()} />;
}

function OldLog() {
  createEffect(() => {
    if (alerts().length > 0) seeAll();
  });
  return (
    <section class="card">
      <Show when={alerts().length > 0} fallback={<p class="panel__empty">No alerts.</p>}>
        <button type="button" class="text-btn" onClick={() => void clearAlerts()}>
          Clear all
        </button>
        <AlertList alerts={alerts()} />
      </Show>
    </section>
  );
}
