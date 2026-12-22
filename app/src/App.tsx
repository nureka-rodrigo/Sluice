import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { watchAlerts } from "./alertsStore";
import { createEffect, createMemo, createSignal, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { demoSnapshot } from "./demo";
import CapDialog from "./CapDialog";
import { filterApps } from "./filter";
import { withLimited } from "./limits";
import { limits, refreshLimits, setLimits } from "./limitsStore";
import LockdownBanner from "./LockdownBanner";
import { UpdateIcon, WarningIcon } from "./icons";
import Shell from "./Shell";
import { EMPTY, EMPTY_SERIES, onSnapshot, onStatus, seedSeries, type State, type View } from "./store";
import { fetchRecent } from "./historyApi";
import { bannerFor, type Action, type Banner } from "./serviceBanner";
import { clearsResult, elevatedAction, type ServiceAction } from "./settings";
import type { DaemonStatus, Elevated, ElevatedAction, ServiceState, Snapshot } from "./types";
import { autoCheck, checkOnOpen, putOfferAway, openReleasePage } from "./updateStore";
import Apps from "./views/Apps";
import Connections from "./views/Connections";
import Traffic from "./views/Traffic";
import Live from "./views/Live";
import Settings from "./views/Settings";

const PNG_DATA_URL = "data:image/png;base64,";

const inTauri = "__TAURI_INTERNALS__" in window;
/** How often the limits are read, so a change made elsewhere shows. */
const LIMITS_EVERY_MS = 5000;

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

  // The service in the Service Control Manager, and the elevated run in progress.
  const [service, setService] = createSignal<ServiceState | null>(null);
  const [busy, setBusy] = createSignal<ElevatedAction | null>(null);
  // How the last run ended and which button it was, until the service state changes.
  const [last, setLast] = createSignal<{ action: ServiceAction; result: Elevated } | null>(null);
  let alive = true;
  onCleanup(() => (alive = false));
  // A newer version found as Sluice opened, until "Not now".
  const [offer, setOffer] = createSignal<string | null>(null);
  // True from a click until its run and the refresh after it are done.
  let settling = false;

  const refreshService = () =>
    invoke<ServiceState>("service_state").then(
      (s) => applyService(s),
      () => applyService("unknown"),
    );

  function applyService(s: ServiceState) {
    if (!alive) return;
    if (clearsResult(settling, service(), s)) setLast(null);
    setService(s);
  }

  // One UAC prompt, started by a click. A second click while one is open does nothing.
  // `shown` is the button that was pressed, for the text that follows.
  async function act(action: ElevatedAction, shown: ServiceAction) {
    if (busy() !== null) return;
    setBusy(action);
    setLast(null);
    settling = true;
    try {
      const result = await invoke<Elevated>("run_service_action", { action });
      if (alive && result.result !== "done") setLast({ action: shown, result });
    } catch {
      if (alive) setLast({ action: shown, result: { result: "failed", code: 0 } });
    } finally {
      if (alive) setBusy(null);
      // Wait for the state the run left behind, so its message is not cleared by it.
      await refreshService();
      settling = false;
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

  onMount(() => onCleanup(watchAlerts(inTauri)));
  onMount(() => {
    if (!inTauri) {
      accept(state().snap);
      const id = setInterval(() => accept(demoSnapshot()), 1000);
      onCleanup(() => clearInterval(id));
      return;
    }

    // Once per launch, and only if the user switched it on.
    if (autoCheck()) void checkOnOpen().then((version) => alive && setOffer(version));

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
    // The Settings screen shows the state even when connected, so it keeps asking.
    const poll = setInterval(() => {
      if (status()?.state !== "connected" || view() === "settings") void refreshService();
    }, 2000);
    onCleanup(() => {
      disposed = true;
      clearInterval(poll);
      for (const p of pending) p.then((unlisten) => unlisten(), () => {});
    });
  });

  const connected = () => status()?.state === "connected";
  // A poll can read "starting" just before the pipe connects, and polling then stops.
  createEffect(() => {
    if (connected()) void refreshService();
  });
  createEffect(() => {
    if (!inTauri) return;
    if (!connected()) {
      setLimits(null);
      return;
    }
    void refreshLimits();
    const id = setInterval(() => void refreshLimits(), LIMITS_EVERY_MS);
    onCleanup(() => clearInterval(id));
  });
  // The service keeps the last few minutes, so the chart opens with them instead of empty.
  // Read once per connection. A failed read just leaves the chart to fill from live samples.
  let seedRun = 0;
  createEffect(() => {
    const run = ++seedRun;
    if (inTauri && !connected()) return;
    fetchRecent(inTauri).then(
      (reply) => {
        if (alive && run === seedRun) setState((st) => seedSeries(st, reply, Date.now() / 1000));
      },
      () => {},
    );
  });
  // The banner only knows Set up and Start: it shows those runs and ignores the rest.
  const banner = createMemo(() => {
    if (!inTauri) return null;
    const b = busy();
    const l = last();
    return bannerFor({
      status: status(),
      service: service(),
      busy: b === "setup" || b === "start" ? b : null,
      last: l && (l.action === "setup" || l.action === "start") ? { action: l.action, result: l.result } : null,
    });
  });
  // Limited apps are listed even without traffic, so a block can be lifted.
  const visibleApps = createMemo(() => filterApps(withLimited(state().snap.apps, limits()), query()));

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
      <LockdownBanner />
      <Show when={banner()}>{(b) => <ServiceBanner banner={b()} onAction={(kind) => void act(elevatedAction(kind, false), kind)} />}</Show>
      <Show when={offer()}>
        {(version) => (
          <UpdateBanner version={version()} onDownload={() => openReleasePage(version())} onDismiss={() => {
            setOffer(null);
            putOfferAway();
          }} />
        )}
      </Show>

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
        <Match when={view() === "settings"}>
          <Settings
            service={service()}
            busy={busy()}
            last={last()}
            inTauri={inTauri}
            onAction={(action, shown) => void act(action, shown)}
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
      <CapDialog />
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

function UpdateBanner(props: { version: string; onDownload: () => void; onDismiss: () => void }) {
  return (
    <div class="banner" role="status">
      <UpdateIcon class="banner__icon banner__icon--info" size={24} />
      <p class="banner__text">Sluice {props.version} is available.</p>
      <button type="button" class="banner__action" onClick={props.onDownload}>
        Download
      </button>
      <button type="button" class="btn" onClick={props.onDismiss}>
        Not now
      </button>
    </div>
  );
}
