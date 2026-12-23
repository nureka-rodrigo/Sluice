// The ping log as a Solid signal, read from the app's Rust side.
import { invoke } from "@tauri-apps/api/core";
import { createSignal, onCleanup, onMount } from "solid-js";
import type { PingView } from "./ping";

const EVERY_MS = 5000;

/** `null` until it has been read. */
export const [ping, setPing] = createSignal<PingView | null>(null);

export async function readPing(): Promise<void> {
  // The last reading stays when a new one does not come.
  await invoke<PingView>("ping_status").then(setPing, () => {});
}

/** Keeps up with it for as long as the calling component lives. */
export function followPing(): void {
  onMount(() => {
    void readPing();
    const timer = setInterval(() => void readPing(), EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });
}
