import { createEffect, Match, onCleanup, onMount, Show, Switch, type JSX } from "solid-js";
import AlertList from "./AlertList";
import { alerts, clearAlerts, seeAll, watchAlerts } from "./alertsStore";
import CapDialog from "./CapDialog";
import { refreshLimits, setLimits } from "./limitsStore";
import { connected, followService } from "./liveStore";
import { shown } from "./look/lookStore";
import { screen } from "./place";
import { act, busy, followServiceState, last, service } from "./serviceStore";
import Shell from "./Shell";
import { applyTheme } from "./theme";
import { setTheme } from "./themeStore";
import Connections from "./views/Connections";
import History from "./views/History";
import Limits from "./views/Limits";
import Now from "./views/Now";
import Settings from "./views/Settings";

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
      <Switch>
        <Match when={screen() === "now"}>
          <Now />
        </Match>
        <Match when={screen() === "history"}>
          <History />
        </Match>
        <Match when={screen() === "connections"}>
          <Connections />
        </Match>
        <Match when={screen() === "limits"}>
          <Limits />
        </Match>
        <Match when={screen() === "log"}>
          <Old>
            <OldLog />
          </Old>
        </Match>
        <Match when={screen() === "settings"}>
          <Old>
            <Settings service={service()} busy={busy()} last={last()} inTauri onAction={(action, shown) => void act(action, shown)} />
          </Old>
        </Match>
      </Switch>
      <CapDialog />
    </Shell>
  );
}

const Old = (props: { children: JSX.Element }) => <div class="content old">{props.children}</div>;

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
