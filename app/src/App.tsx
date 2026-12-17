import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { createSignal, Index, Match, onCleanup, onMount, Show, Switch } from "solid-js";
import { demoSnapshot } from "./demo";
import { formatBytes, formatRate } from "./format";
import { pushSnapshot, sparklinePoints } from "./history";
import { AppsIcon, ErrorIcon, FavoriteIcon } from "./icons";
import type { AppStat, DaemonStatus, Snapshot } from "./types";

const SUPPORT_URL = "https://buymeacoffee.com/nureka.rodrigo";
const PNG_DATA_URL = "data:image/png;base64,";
const SPARK_W = 80;
const SPARK_H = 20;

const inTauri = "__TAURI_INTERNALS__" in window;
const NO_PEAK = { bps: 0, unix_ms: 0 };
const EMPTY: Snapshot = {
  unix_ms: 0,
  apps: [],
  peak_today: { down: NO_PEAK, up: NO_PEAK },
  session_total: { up: 0, down: 0 },
  daemon: { mem_bytes: 0, cpu_pct: 0 },
};

export default function App() {
  const [snap, setSnap] = createSignal<Snapshot>(inTauri ? EMPTY : demoSnapshot());
  const [history, setHistory] = createSignal(new Map<string, number[]>());
  const [status, setStatus] = createSignal<DaemonStatus | null>(null);
  // App id -> PNG data URL, or null when the executable has no usable icon.
  const [icons, setIcons] = createSignal(new Map<string, string | null>());
  const requested = new Set<string>();

  const accept = (s: Snapshot) => {
    setSnap(s);
    setHistory((h) => pushSnapshot(h, s));
    if (inTauri) requestIcons(s.apps);
  };

  const applyStatus = (s: DaemonStatus) => {
    setStatus(s);
    // No snapshots arrive while disconnected: do not leave stale rows up.
    if (s.state !== "connected") {
      setSnap(EMPTY);
      setHistory(new Map());
    }
  };

  function requestIcons(apps: AppStat[]) {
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
      accept(snap());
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

  const total = () =>
    snap().apps.reduce(
      (acc, a) => ({ up: acc.up + a.rate.up_bps, down: acc.down + a.rate.down_bps }),
      { up: 0, down: 0 },
    );

  const openSupport = (e: MouseEvent) => {
    if (!inTauri) return;
    e.preventDefault();
    void invoke("open_support_page");
  };

  return (
    <div class="shell">
      <header class="app-bar">
        <h1 class="app-bar__title">Sluice</h1>
        <Show when={!inTauri}>
          <span class="chip" title="Not connected to the Sluice service; these numbers are made up">
            demo data
          </span>
        </Show>
        <div class="app-bar__totals" role="group" aria-label="Total speed">
          <span class="down" title="Download">↓ {formatRate(total().down)}</span>
          <span class="up" title="Upload">↑ {formatRate(total().up)}</span>
        </div>
        <a
          class="text-button"
          href={SUPPORT_URL}
          target="_blank"
          rel="noopener"
          onClick={openSupport}
        >
          <FavoriteIcon size={18} />
          Support Sluice
        </a>
      </header>

      <main class="content">
        <Switch>
          <Match when={status()?.state === "not_running"}>
            <ServiceBanner text="Sluice service is not running (start sluiced as administrator)" />
          </Match>
          <Match when={mismatch()}>
            {(s) => (
              <ServiceBanner
                text={`Sluice service is version ${s().daemon_version}, this client is version ${s().client_version}; update both`}
              />
            )}
          </Match>
        </Switch>

        <section class="card">
          <table class="apps">
            <thead>
              <tr>
                <th class="col-icon"><span class="visually-hidden">Icon</span></th>
                <th>App</th>
                <th class="num">Download</th>
                <th class="num">Upload</th>
                <th class="num">Total</th>
                <th class="col-spark">Last 60 s</th>
              </tr>
            </thead>
            <tbody>
              <Index
                each={snap().apps}
                fallback={
                  <tr class="empty">
                    <td colSpan={6}>
                      {status()?.state === "connected"
                        ? "No app has used the network in the last 10 seconds."
                        : "Per-app speeds show here once the Sluice service is running."}
                    </td>
                  </tr>
                }
              >
                {(a) => (
                  <tr classList={{ idle: a().rate.up_bps + a().rate.down_bps === 0 }}>
                    <td class="col-icon">
                      <Show when={icons().get(a().app)} fallback={<AppsIcon class="app-icon generic" size={20} />}>
                        {(url) => <img class="app-icon" src={url()} width={20} height={20} alt="" />}
                      </Show>
                    </td>
                    <td class="name" title={a().app}>{a().name}</td>
                    <td class="num down">{formatRate(a().rate.down_bps)}</td>
                    <td class="num up">{formatRate(a().rate.up_bps)}</td>
                    <td class="num">{formatBytes(a().total.down + a().total.up)}</td>
                    <td class="col-spark">
                      <svg
                        class="spark"
                        width={SPARK_W}
                        height={SPARK_H}
                        viewBox={`0 0 ${SPARK_W} ${SPARK_H}`}
                        aria-hidden="true"
                      >
                        <polyline points={sparklinePoints(history().get(a().app) ?? [], SPARK_W, SPARK_H)} />
                      </svg>
                    </td>
                  </tr>
                )}
              </Index>
            </tbody>
          </table>
        </section>
      </main>
    </div>
  );
}

function ServiceBanner(props: { text: string }) {
  return (
    <div class="banner" role="status">
      <ErrorIcon class="banner__icon" size={24} />
      <p class="banner__text">{props.text}</p>
    </div>
  );
}
