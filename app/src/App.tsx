import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { createMemo, createSignal, Match, onCleanup, onMount, Switch } from "solid-js";
import { demoSnapshot } from "./demo";
import { filterApps } from "./filter";
import { WarningIcon } from "./icons";
import Shell from "./Shell";
import { EMPTY, EMPTY_SERIES, onSnapshot, onStatus, type State, type View } from "./store";
import type { DaemonStatus, Snapshot } from "./types";
import Apps from "./views/Apps";
import Connections from "./views/Connections";
import Traffic from "./views/Traffic";
import Live from "./views/Live";

const PNG_DATA_URL = "data:image/png;base64,";

const inTauri = "__TAURI_INTERNALS__" in window;

export default function App() {
  const [state, setState] = createSignal<State>({
    snap: inTauri ? EMPTY : demoSnapshot(),
    status: null,
    series: EMPTY_SERIES,
    spark: new Map(),
  });
  const [view, setView] = createSignal<View>("live");
  const [query, setQuery] = createSignal("");
  // App id -> PNG data URL, or null when the executable has no usable icon.
  const [icons, setIcons] = createSignal(new Map<string, string | null>());
  const requested = new Set<string>();

  const status = () => state().status;

  const accept = (s: Snapshot) => {
    setState((st) => onSnapshot(st, s));
    if (inTauri) requestIcons(s.apps);
  };

  const applyStatus = (s: DaemonStatus) => setState((st) => onStatus(st, s));

  function requestIcons(apps: { app: string }[]) {
    for (const a of apps) {
      if (requested.has(a.app)) continue;
      requested.add(a.app);
      invoke<unknown>("app_icon", { path: a.app })
        // Only a PNG data URL may become an <img src>; anything else shows the generic icon.
        .then((url) => (typeof url === "string" && url.startsWith(PNG_DATA_URL) ? url : null), () => null)
        .then((url) => setIcons((m) => new Map(m).set(a.app, url)));
    }
  }

  onMount(() => {
    if (!inTauri) {
      accept(state().snap);
      const id = setInterval(() => accept(demoSnapshot()), 1000);
      onCleanup(() => clearInterval(id));
      return;
    }

    let disposed = false;
    const pending: Promise<UnlistenFn>[] = [
      listen<DaemonStatus>("daemon-status", (e) => {
        if (disposed) return;
        applyStatus(e.payload);
      }),
      listen<Snapshot>("snapshot", (e) => {
        if (disposed) return;
        accept(e.payload);
      }),
    ];
    // Only use the polled status if no event has set one yet.
    invoke<DaemonStatus>("daemon_status").then(
      (s) => !disposed && status() === null && applyStatus(s),
      () => !disposed && status() === null && applyStatus({ state: "not_running" }),
    );
    onCleanup(() => {
      disposed = true;
      for (const p of pending) p.then((unlisten) => unlisten(), () => {});
    });
  });

  const mismatch = () => {
    const s = status();
    return s?.state === "version_mismatch" ? s : null;
  };

  const connected = () => status()?.state === "connected";
  const visibleApps = createMemo(() => filterApps(state().snap.apps, query()));

  const openSupport = (e: MouseEvent) => {
    if (!inTauri) return;
    e.preventDefault();
    void invoke("open_support_page");
  };

  return (
    <Shell
      view={view()}
      onView={setView}
      query={query()}
      onQuery={setQuery}
      inTauri={inTauri}
      onSupport={openSupport}
    >
      <Switch>
        <Match when={status()?.state === "not_running"}>
          <ServiceBanner text="Sluice service is not running (start sluiced as administrator)" />
        </Match>
        <Match when={mismatch()}>
          {(s) => (
            <ServiceBanner
              text={`Sluice service ${s().daemon_version} (protocol ${s().daemon_protocol}) does not match this app ${s().client_version} (protocol ${s().client_protocol}). Run the same build of both.`}
            />
          )}
        </Match>
      </Switch>

      <Switch
        fallback={
          <Live
            snap={state().snap}
            series={state().series}
            query={query()}
            connected={connected()}
            inTauri={inTauri}
            icons={icons()}
            onSeeAll={() => setView("apps")}
            onOpenConnections={() => setView("connections")}
          />
        }
      >
        <Match when={view() === "apps"}>
          <Apps
            apps={visibleApps()}
            query={query()}
            connected={connected()}
            icons={icons()}
            spark={state().spark}
          />
        </Match>
        <Match when={view() === "connections"}>
          <Connections
            query={query()}
            connected={!inTauri || connected()}
            inTauri={inTauri}
            icons={icons()}
            onRows={(rows) => inTauri && requestIcons(rows)}
          />
        </Match>
        <Match when={view() === "traffic"}>
          <Traffic
            query={query()}
            connected={!inTauri || connected()}
            inTauri={inTauri}
            icons={icons()}
            onApps={(apps) => inTauri && requestIcons(apps)}
          />
        </Match>
      </Switch>
    </Shell>
  );
}

function ServiceBanner(props: { text: string }) {
  return (
    <div class="banner" role="status">
      <WarningIcon class="banner__icon" size={24} />
      <p class="banner__text">{props.text}</p>
    </div>
  );
}
