// The watch for look-alike Wi-Fi. Off until it is turned on, as it needs location access.
import { invoke } from "@tauri-apps/api/core";
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { giveFocus } from "./focus";
import Matter, { Item } from "./Matter";
import Toggle from "./Toggle";

interface WifiView {
  on: boolean;
  access: "unknown" | "read" | "not_connected" | "needs_location" | "no_wifi";
  warned: { key: string; name: string }[];
}

const EVERY_MS = 10_000;

/** What the last look found, where there is something to say. */
function found(view: WifiView | null): string | null {
  if (!view?.on || view.warned.length > 0) return null;
  if (view.access === "not_connected") return "Not on Wi-Fi now. Windows may ask for location access when you join.";
  if (view.access === "no_wifi") return "This PC has no Wi-Fi switched on.";
  return null;
}

export default function WifiSettings() {
  const [view, setView] = createSignal<WifiView | null>(null);
  const [trouble, setTrouble] = createSignal<string | null>(null);
  let matter!: HTMLDivElement;

  const load = () =>
    invoke<WifiView>("wifi_status").then(setView, () => view() === null && setTrouble("Could not read this setting."));
  /** Looks again, as after a change in Windows Settings. */
  const check = () =>
    void invoke("wifi_check")
      .catch(() => {})
      .then(load);
  onMount(() => {
    check();
    const timer = setInterval(() => void load(), EVERY_MS);
    window.addEventListener("focus", check);
    onCleanup(() => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
    });
  });
  const run = async (command: string, args: Record<string, unknown>, failed: string) => {
    setTrouble(null);
    await invoke(command, args).catch(() => setTrouble(failed));
    await load();
  };

  return (
    <Matter title="Wi-Fi safety" setting="wifi">
      <div class="matter__body" ref={matter}>
        <Toggle
          label="Warn about look-alike Wi-Fi"
          note={
            <>
              Tells you when a network you know by name turns up without its security. It looks every 30 seconds. Windows only lets
              an app read the Wi-Fi with location access for desktop apps. The names of networks stay on this PC, and turning this
              off forgets them. {found(view())}
            </>
          }
          trouble={trouble()}
          checked={view()?.on === true}
          disabled={view() === null}
          onChange={(on) => void run("wifi_set", { on }, "Could not change the setting.")}
        />
        <Show when={view()?.on && view()?.access === "needs_location"}>
          <Item name="Location access is off" note="Turn it on for desktop apps, then come back here.">
            <button type="button" class="do" onClick={() => void run("open_location_settings", {}, "Could not open Windows Settings.")}>
              Open location settings
            </button>
          </Item>
        </Show>
        <For each={view()?.on ? view()!.warned : []}>
          {(network) => (
            <Item name={network.name} note="It was secured before, and is not now. Check that you joined the right network.">
              <button
                type="button"
                class="do"
                aria-label={`This is expected for ${network.name}`}
                onClick={async () => {
                  await run("wifi_trust", { key: network.key }, "Could not change the setting.");
                  if (!matter.contains(document.activeElement)) giveFocus(matter.querySelector<HTMLElement>("input"));
                }}
              >
                This is expected
              </button>
            </Item>
          )}
        </For>
      </div>
    </Matter>
  );
}
