// The look-alike Wi-Fi watch, in Settings. Off until turned on.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { WifiIcon } from "../icons";
import { SettingRow, SettingsCard, Switch } from "../SettingsParts";

interface WifiView {
  on: boolean;
  access: "unknown" | "read" | "not_connected" | "needs_location" | "no_wifi";
  warned: { key: string; name: string }[];
}

const EVERY_MS = 10_000;

/** What the last look found, where there is something to say. */
function state(view: WifiView | null): string | null {
  if (!view?.on) return null;
  if (view.warned.length > 0) return "A look-alike Wi-Fi is joined, see below.";
  if (view.access === "needs_location") return "Windows refused: location access for desktop apps is off.";
  if (view.access === "not_connected") return "Not on Wi-Fi now. Windows may ask for location access when you join.";
  if (view.access === "no_wifi") return "This PC has no Wi-Fi switched on.";
  return null;
}

export default function WifiCard(props: { inTauri: boolean }) {
  const [view, setView] = createSignal<WifiView | null>(null);
  const [unread, setUnread] = createSignal<string | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  const load = () =>
    invoke<WifiView>("wifi_status").then(
      (v) => {
        setView(v);
        setUnread(null);
      },
      () => setUnread("Could not read this setting."),
    );
  /** Look again, as after a change in Windows Settings. */
  const check = () =>
    void invoke("wifi_check")
      .catch(() => {})
      .then(load);
  onMount(() => {
    if (!props.inTauri) return;
    check();
    const timer = setInterval(() => void load(), EVERY_MS);
    window.addEventListener("focus", check);
    onCleanup(() => {
      clearInterval(timer);
      window.removeEventListener("focus", check);
    });
  });

  const run = (command: string, args: Record<string, unknown>, failed: string) => {
    setError(null);
    return invoke(command, args)
      .catch(() => setError(failed))
      .then(load);
  };
  const problem = () => error() ?? unread();

  return (
    <SettingsCard
      id="settings-wifi"
      title="Wi-Fi safety"
      icon={<WifiIcon size={24} />}
      description="A warning when a network you know by name turns up without its security."
    >
      <SettingRow
        label="Warn about look-alike Wi-Fi"
        labelFor="wifi-watch"
        helper="Checks every 30 seconds while Sluice is open or in the tray. Windows lets an app read the Wi-Fi only with location access for desktop apps. Network names are kept on this PC, and turning this off forgets them."
        helperId="wifi-watch-note"
        note={problem() ?? state(view())}
        noteTone={problem() ? "error" : undefined}
      >
        <Switch
          id="wifi-watch"
          checked={view()?.on ?? false}
          disabled={!props.inTauri || view() === null}
          describedBy="wifi-watch-note"
          onChange={(on, input) => {
            input.checked = view()?.on ?? false;
            void run("wifi_set", { on }, "Could not change the setting.");
          }}
        />
      </SettingRow>
      <Show when={view()?.on && view()?.access === "needs_location"}>
        <SettingRow label="Location access is off" helper="Turn it on for desktop apps, then come back here.">
          <button
            type="button"
            class="btn btn--outlined"
            onClick={() => void run("open_location_settings", {}, "Could not open Windows Settings.")}
          >
            Open location settings
          </button>
        </SettingRow>
      </Show>
      <For each={view()?.on ? view()!.warned : []}>
        {(network) => (
          <SettingRow label={network.name} helper="Secured before, and not now. Check that you joined the right network.">
            <button
              type="button"
              class="btn btn--outlined"
              aria-label={`This is expected for ${network.name}`}
              onClick={() => {
                // The row goes, so the focus would go with it.
                document.getElementById("wifi-watch")?.focus();
                void run("wifi_trust", { key: network.key }, "Could not change the setting.");
              }}
            >
              This is expected
            </button>
          </SettingRow>
        )}
      </For>
    </SettingsCard>
  );
}
