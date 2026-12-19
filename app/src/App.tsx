import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { createMemo, createSignal, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { demoSnapshot } from "./demo";
import { filterApps } from "./filter";
import { WarningIcon } from "./icons";
import Shell from "./Shell";
import { EMPTY, EMPTY_SERIES, onSnapshot, onStatus, type State, type View } from "./store";
import { bannerFor, type Action, type Banner } from "./serviceBanner";
import type { DaemonStatus, Elevated, ServiceState, Snapshot } from "./types";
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

  // The service in the Service Control Manager, and the Set up or Start run in progress.
  const [service, setService] = createSignal<ServiceState | null>(null);
  const [busy, setBusy] = createSignal<Action | null>(null);
  // How the last Set up or Start ended, until the service state changes.
  const [last, setLast] = createSignal<{ action: Action; result: Elevated } | null>(null);
  let alive = true;
  onCleanup(() => (alive = false));

  const refreshService = () =>
    invoke<ServiceState>("service_state").then(
      (s) => applyService(s),
      () => applyService("unknown"),
    );

  function applyService(s: ServiceState) {
    if (!alive) return;
    if (service() !== s) setLast(null);
    setService(s);
  }

  // One UAC prompt, started by a click. A second click while one is open does nothing.
  async function act(kind: Action) {
    if (busy() !== null) return;
    setBusy(kind);
    setLast(null);
    try {
      const result = await invoke<Elevated>(kind === "setup" ? "setup_service" : "start_service");
      if (alive && result.result !== "done") setLast({ action: kind, result });
    } catch {
      if (alive) setLast({ action: kind, result: { result: "failed", code: 0 } });
    } finally {
      if (alive) setBusy(null);
      void refreshService();
    }
  }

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
    // Ask for the service state now and every 2 s while the daemon is not connected.
    void refreshService();
    const poll = setInterval(() => {
      if (status()?.state !== "connected") void refreshService();
    }, 2000);
    onCleanup(() => {
      disposed = true;
      clearInterval(poll);
      for (const p of pending) p.then((unlisten) => unlisten(), () => {});
    });
  });

  const connected = () => status()?.state === "connected";
  const banner = createMemo(() =>
    inTauri ? bannerFor({ status: status(), service: service(), busy: busy(), last: last() }) : null,
  );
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
      <Show when={banner()}>{(b) => <ServiceBanner banner={b()} onAction={act} />}</Show>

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

function ServiceBanner(props: { banner: Banner; onAction: (kind: Action) => void }) {
  return (
    <div class="banner" role="status">
      <WarningIcon class="banner__icon" size={24} />
      <p class="banner__text">{props.banner.text}</p>
      <Show when={props.banner.action}>
        {(a) => (
          <button type="button" class="banner__action" disabled={a().busy} onClick={() => props.onAction(a().kind)}>
            {a().label}
          </button>
        )}
      </Show>
    </div>
  );
}
