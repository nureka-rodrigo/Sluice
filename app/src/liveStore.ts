// What the service says about this moment and the minutes before it, as Solid signals.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { batch, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { fetchRecent } from "./historyApi.ts";
import { DRY, fill, pour, type Water } from "./picture/streams.ts";
import type { DaemonStatus, Snapshot } from "./types";

const NO_PEAK = { bps: 0, unix_ms: 0 };
const EMPTY: Snapshot = {
  unix_ms: 0,
  apps: [],
  peak_today: { down: NO_PEAK, up: NO_PEAK },
  session_total: { up: 0, down: 0 },
  daemon: { mem_bytes: 0, cpu_pct: 0 },
  connections: { total: 0, apps: 0 },
};

/** The newest second. Empty while the service does not answer. */
export const [snap, setSnap] = createSignal<Snapshot>(EMPTY);
/** `null` until it is known. */
export const [status, setStatus] = createSignal<DaemonStatus | null>(null);
/** Every app's traffic over the last minutes. It outlives a restart of the service. */
export const [water, setWater] = createSignal<Water>(DRY);
/** Counts the times the service's own minutes came in, which can change the whole picture at once. */
export const [refills, setRefills] = createSignal(0);

export const connected = () => status()?.state === "connected";

/** Follows the service for as long as the calling component lives. */
export function followService(): void {
  let alive = true;
  onMount(() => {
    const listening: Promise<UnlistenFn>[] = [
      listen<DaemonStatus>("daemon-status", (e) => {
        setStatus(e.payload);
        if (e.payload.state !== "connected") setSnap(EMPTY);
      }),
      // In one go, or for a moment the one speaks of traffic that the other does not have.
      listen<Snapshot>("snapshot", (e) =>
        batch(() => {
          setSnap(e.payload);
          setWater((w) => pour(w, e.payload));
        }),
      ),
    ];
    // Only if no event was first.
    const first = (s: DaemonStatus) => alive && status() === null && setStatus(s);
    invoke<DaemonStatus>("daemon_status").then(first, () => first({ state: "not_running" }));
    onCleanup(() => {
      for (const l of listening) l.then((stop) => stop(), () => {});
    });
  });
  onCleanup(() => (alive = false));

  // Once per connection. If it cannot be read, the picture fills up from now on.
  createEffect(() => {
    if (!connected()) return;
    fetchRecent(true).then(
      ({ rates }) => {
        if (!alive || !rates) return;
        batch(() => {
          setWater((w) => fill(w, rates));
          setRefills((n) => n + 1);
        });
      },
      () => {},
    );
  });
}
