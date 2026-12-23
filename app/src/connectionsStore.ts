// The connections of this PC as a Solid signal. The service only sends them while something shows them.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createSignal, onCleanup, onMount } from "solid-js";
import { connectionStream } from "./connectionsStream";
import { connected } from "./liveStore";
import type { ConnectionsFrame } from "./types";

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
