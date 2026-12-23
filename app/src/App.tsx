import { Match, onCleanup, onMount, Switch } from "solid-js";
import { watchAlerts } from "./alertsStore";
import { followLimits } from "./limitsStore";
import { followService } from "./liveStore";
import { answerCalls, screen } from "./place";
import { followServiceState } from "./serviceStore";
import Shell from "./Shell";
import Connections from "./views/Connections";
import History from "./views/History";
import Limits from "./views/Limits";
import Log from "./views/Log";
import Now from "./views/Now";
import Settings from "./views/Settings";

export default function App() {
  followService();
  followServiceState(() => screen() === "settings");
  onMount(() => onCleanup(watchAlerts()));
  followLimits();
  answerCalls();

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
          <Log />
        </Match>
        <Match when={screen() === "settings"}>
          <Settings />
        </Match>
      </Switch>
    </Shell>
  );
}

