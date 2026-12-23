// The programs' own icons, asked for when one is first shown.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";

const PNG = "data:image/png;base64,";

/** App to its icon, or to `null` when it has none. */
export const [icons, setIcons] = createSignal<Map<string, string | null>>(new Map());
const asked = new Set<string>();

function want(app: string): void {
  if (app === "" || asked.has(app)) return;
  asked.add(app);
  invoke<unknown>("app_icon", { path: app })
    // Only a picture may become the source of one.
    .then((url) => (typeof url === "string" && url.startsWith(PNG) ? url : null), () => null)
    .then((url) => setIcons((all) => new Map(all).set(app, url)));
}

export function wantIcons(apps: { app: string }[]): void {
  for (const a of apps) want(a.app);
}

/** The icon, or `null` while there is none. */
export function iconOf(app: string): string | null {
  want(app);
  return icons().get(app) ?? null;
}
