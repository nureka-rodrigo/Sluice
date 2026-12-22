// The ping and dropout log, on the Connections screen. Off until turned on.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { PulseIcon } from "../icons";
import { dropoutText, hourPath, lossText, msText, type PingView } from "../ping";
import { SettingRow, SettingsCard, Switch } from "../SettingsParts";

const EVERY_MS = 5_000;
const W = 600;
const H = 48;
const SHOWN = 5;

export default function PingCard(props: { inTauri: boolean }) {
  const [view, setView] = createSignal<PingView | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  const load = () =>
    invoke<PingView>("ping_status").then(
      (v) => setView(v),
      () => setError("Could not read the ping log."),
    );
  onMount(() => {
    if (!props.inTauri) return;
    void load();
    const timer = setInterval(() => void load(), EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });

  const set = (on: boolean) => {
    setError(null);
    void invoke("ping_set", { on })
      .catch(() => setError("Could not change the setting."))
      .then(load);
  };

  return (
    <SettingsCard
      id="ping"
      title="Connection quality"
      icon={<PulseIcon size={24} />}
      description="Whether a lag or a drop was your Wi-Fi or beyond it."
    >
      <SettingRow
        label="Watch the connection"
        labelFor="ping-watch"
        helper="Pings your router and 1.1.1.1, a Cloudflare server, every 5 seconds while Sluice is open or in the tray. Off, nothing is sent."
        helperId="ping-watch-note"
        note={error()}
        noteTone="error"
      >
        <Switch
          id="ping-watch"
          checked={view()?.on ?? false}
          disabled={!props.inTauri || view() === null}
          describedBy="ping-watch-note"
          onChange={(on, input) => {
            input.checked = view()?.on ?? false;
            set(on);
          }}
        />
      </SettingRow>
      <Show when={view()?.on}>
        <div class="ping">
          <dl class="ping__now">
            <div>
              <dt>Router</dt>
              <dd>{view()?.last ? msText(view()!.last!.router_ms) : "…"}</dd>
            </div>
            <div>
              <dt>Internet</dt>
              <dd>{view()?.last ? msText(view()!.last!.internet_ms) : "…"}</dd>
            </div>
            <div>
              <dt>Lost in the last hour</dt>
              <dd>{lossText(view()?.minutes ?? []) ?? "…"}</dd>
            </div>
          </dl>
          <svg class="ping__graph" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="img" aria-label="Ping over the last hour">
            <path d={hourPath(view()?.minutes ?? [], Date.now() / 1000, W, H)} />
          </svg>
          <Show when={(view()?.dropouts.length ?? 0) > 0} fallback={<p class="ping__none">No dropouts in the last day.</p>}>
            <ul class="ping__drops">
              <For each={view()!.dropouts.slice(0, SHOWN)}>{(d) => <li>{dropoutText(d)}</li>}</For>
            </ul>
            <Show when={view()!.dropouts.length > SHOWN}>
              <p class="ping__none">{view()!.dropouts.length - SHOWN} more in the last day.</p>
            </Show>
          </Show>
        </div>
      </Show>
    </SettingsCard>
  );
}
