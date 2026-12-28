// The connections of this PC as a Solid signal. The service only sends them while something shows them.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { inCountry, isServiceHost, type Proto, type SortKey, type Where } from "./connections";
import { connectionStream } from "./connectionsStream";
import { connected } from "./liveStore";
import { go } from "./place";
import type { Connection, ConnectionsFrame } from "./types";

// How the screen shows them. It lasts until the window closes.
export const [sorted, setSorted] = createSignal<{ key: SortKey; dir: "asc" | "desc" }>({ key: "down", dir: "desc" });
export const [where, setWhere] = createSignal<Where>("all");
export const [proto, setProto] = createSignal<Proto>("all");
export const [grouped, setGrouped] = createSignal(false);
/** Opens the screen with nothing but what leads to one country. */
export function showCountry(code: string): void {
  setProto("all");
  setWhere(inCountry(code));
  go("connections");
}
/** The groups that are folded away under their header. */
export const [folded, setFolded] = createSignal<ReadonlySet<string>>(new Set());

const [frame, setFrame] = createSignal<ConnectionsFrame | null>(null);

const stream = connectionStream(
  {
    listen: (onFrame) => listen<ConnectionsFrame>("connections", (e) => onFrame(e.payload)),
    start: () => invoke("connections_start"),
    stop: () => invoke("connections_stop"),
    hidden: () => document.hidden,
  },
  (f) => Array.isArray(f?.rows) && setFrame(f),
);
// A screen and an app's page can both show them.
let users = 0;

/** The newest second, for as long as the calling component lives. `null` until there is one. */
export function followConnections(): () => ConnectionsFrame | null {
  onMount(() => {
    users += 1;
    if (users === 1) {
      stream.mount();
      document.addEventListener("visibilitychange", stream.visibilityChanged);
    }
    onCleanup(() => {
      users -= 1;
      if (users > 0) return;
      document.removeEventListener("visibilitychange", stream.visibilityChanged);
      stream.unmount();
      setFrame(null);
    });
  });
  // Rows from before the service went away would look like a live list.
  return () => (connected() ? frame() : null);
}

const SERVICES_EVERY_MS = 10_000;

/** Which services each process among `rows` runs that can run some. Those of a process that has gone are kept, for its rows that are still fading out. */
export function followServices(rows: () => Connection[]): () => ReadonlyMap<number, string[]> {
  const [services, setServices] = createSignal<ReadonlyMap<number, string[]>>(new Map());
  let asking = false;
  let asked = 0;
  const load = () => {
    if (!connected() || document.hidden || asking) return;
    asking = true;
    asked = Date.now();
    invoke<Record<string, string[]>>("service_names")
      .then(
        (names) => setServices((old) => new Map([...old, ...Object.entries(names).map(([pid, list]) => [Number(pid), list] as const)])),
        () => {},
      )
      .finally(() => (asking = false));
  };
  const timer = setInterval(load, SERVICES_EVERY_MS);
  onCleanup(() => clearInterval(timer));
  // A process not listed yet is asked about at once, but at most once a second.
  createEffect(() => {
    const unknown = rows().some((c) => isServiceHost(c) && !services().has(c.pid));
    if (unknown && Date.now() - asked > 1_000) load();
  });
  return services;
}
