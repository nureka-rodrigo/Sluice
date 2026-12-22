// The look-alike Wi-Fi watch, in Settings. Off until turned on.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { WifiIcon } from "../icons";
import { SettingRow, SettingsCard, Switch } from "../SettingsParts";

interface WifiView {
  on: boolean;
  access: "unknown" | "read" | "needs_location" | "no_wifi";
  warned: string[];
}

const EVERY_MS = 10_000;

export default function WifiCard(props: { inTauri: boolean }) {
  const [view, setView] = createSignal<WifiView | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  const load = () =>
    invoke<WifiView>("wifi_status").then(
      (v) => setView(v),
      () => setError("Could not read this setting."),
    );
  onMount(() => {
    if (!props.inTauri) return;
    void load();
    const timer = setInterval(() => void load(), EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });

  const run = (command: string, args: Record<string, unknown>, failed: string) => {
    setError(null);
    void invoke(command, args)
      .catch(() => setError(failed))
      .then(load);
  };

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
        helper="Checks the network you are on every 30 seconds while Sluice is open or in the tray. Windows lets an app read it only with location access for desktop apps."
        helperId="wifi-watch-note"
        note={error()}
        noteTone="error"
      >
        <Switch
          id="wifi-watch"
          checked={view()?.on ?? false}
          disabled={!props.inTauri || view() === null}
          describedBy="wifi-watch-note"
          onChange={(on, input) => {
            input.checked = view()?.on ?? false;
            run("wifi_set", { on }, "Could not change the setting.");
          }}
        />
      </SettingRow>
      <Show when={view()?.on && view()?.access === "needs_location"}>
        <SettingRow label="Location access is off" helper="Windows does not let Sluice read the Wi-Fi until you turn it on for desktop apps.">
          <button
            type="button"
            class="btn btn--outlined"
            onClick={() => run("open_location_settings", {}, "Could not open Windows Settings.")}
          >
            Open location settings
          </button>
        </SettingRow>
      </Show>
      <Show when={view()?.on && view()?.access === "no_wifi"}>
        <SettingRow label="No Wi-Fi to watch" helper="This PC has none switched on." />
      </Show>
      <For each={view()?.on ? view()!.warned : []}>
        {(ssid) => (
          <SettingRow label={ssid} helper="Secured before, and not now. Check that you joined the right network.">
            <button
              type="button"
              class="btn btn--outlined"
              onClick={() => run("wifi_trust", { ssid }, "Could not change the setting.")}
            >
              This is expected
            </button>
          </SettingRow>
        )}
      </For>
    </SettingsCard>
  );
}
