import { createSignal, For, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import {
  actionLabel,
  DATA_FOLDER_TEXT,
  elevatedAction,
  resultText,
  RETENTION_TEXT,
  serviceCard,
  STARTUP_NOTE,
  type ServiceAction,
} from "../settings";
import { choosePreference, preference } from "../themeStore";
import type { ThemePreference } from "../theme";
import type { Elevated, ElevatedAction, ServiceState } from "../types";

interface Props {
  service: ServiceState | null;
  /** The elevated run in progress, if any: every button waits for it. */
  busy: ElevatedAction | null;
  last: { action: ServiceAction; result: Elevated } | null;
  /** False in a plain browser, where there is no service and no registry. */
  inTauri: boolean;
  onAction: (action: ElevatedAction, shown: ServiceAction) => void;
}

const THEMES: { value: ThemePreference; label: string }[] = [
  { value: "system", label: "Follow Windows" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

/** The Settings screen: the service, the theme, opening at sign-in, and where history lives. */
export default function Settings(props: Props) {
  const card = () => serviceCard(props.inTauri ? props.service : null);
  const message = () => {
    const l = props.last;
    return l ? resultText(l.action, l.result) : null;
  };

  // Uninstall asks first, and keeps the history unless the box is ticked.
  const [confirming, setConfirming] = createSignal(false);
  const [deleteHistory, setDeleteHistory] = createSignal(false);
  const closeConfirm = () => {
    setConfirming(false);
    setDeleteHistory(false);
  };
  const press = (a: ServiceAction) => {
    if (a === "uninstall") setConfirming(true);
    else props.onAction(elevatedAction(a, false), a);
  };
  const remove = () => {
    props.onAction(elevatedAction("uninstall", deleteHistory()), "uninstall");
    closeConfirm();
  };

  // Open at sign-in: null until the first read, or in a browser.
  const [startup, setStartup] = createSignal<boolean | null>(null);
  const [startupError, setStartupError] = createSignal<string | null>(null);
  onMount(() => {
    if (!props.inTauri) return;
    invoke<boolean>("autostart_state").then(setStartup, () => setStartup(null));
  });
  const toggleStartup = (on: boolean) => {
    setStartupError(null);
    invoke<boolean>("autostart_set", { on }).then(setStartup, (e) => {
      setStartupError(typeof e === "string" && e ? e : "Could not change the setting.");
    });
  };

  return (
    <div class="settings">
      <section class="card settings-card" aria-labelledby="settings-service">
        <h2 id="settings-service" class="settings-card__title">Service</h2>
        <p class="settings-card__text">
          The Sluice service watches network use for every app. Its state: <strong>{card().label}</strong>.
        </p>
        <div class="settings-row">
          <For each={card().actions}>
            {(a) => (
              <button type="button" class="settings-btn" disabled={props.busy !== null} onClick={() => press(a)}>
                {actionLabel(a)}
              </button>
            )}
          </For>
          <Show when={props.busy !== null}>
            <span class="settings-card__note" role="status">Waiting for Windows.</span>
          </Show>
        </div>
        <Show when={message()}>{(m) => <p class="settings-card__note" role="status">{m()}</p>}</Show>
        <Show when={confirming()}>
          <div class="settings-confirm" role="group" aria-label="Remove the Sluice service">
            <p class="settings-card__text">Remove the Sluice service? Sluice will stop recording until you set it up again.</p>
            <label class="settings-check">
              <input type="checkbox" checked={deleteHistory()} onChange={(e) => setDeleteHistory(e.currentTarget.checked)} />
              Also delete my history
            </label>
            <div class="settings-row">
              <button type="button" class="settings-btn settings-btn--text" onClick={closeConfirm}>Cancel</button>
              <button type="button" class="settings-btn" disabled={props.busy !== null} onClick={remove}>Remove</button>
            </div>
          </div>
        </Show>
      </section>

      <section class="card settings-card" aria-labelledby="settings-appearance">
        <h2 id="settings-appearance" class="settings-card__title">Appearance</h2>
        <div class="settings-row" role="radiogroup" aria-labelledby="settings-appearance">
          <For each={THEMES}>
            {(t) => (
              <label class="settings-check">
                <input
                  type="radio"
                  name="theme"
                  checked={preference() === t.value}
                  onChange={() => choosePreference(t.value)}
                />
                {t.label}
              </label>
            )}
          </For>
        </div>
      </section>

      <section class="card settings-card" aria-labelledby="settings-startup">
        <h2 id="settings-startup" class="settings-card__title">Startup</h2>
        <label class="settings-check">
          <input
            type="checkbox"
            checked={startup() === true}
            disabled={!props.inTauri || startup() === null}
            onChange={(e) => toggleStartup(e.currentTarget.checked)}
          />
          Open Sluice when I sign in
        </label>
        <p class="settings-card__note">{STARTUP_NOTE}</p>
        <Show when={startupError()}>{(e) => <p class="settings-card__note" role="status">{e()}</p>}</Show>
      </section>

      <section class="card settings-card" aria-labelledby="settings-data">
        <h2 id="settings-data" class="settings-card__title">Data</h2>
        <p class="settings-card__text">{RETENTION_TEXT}</p>
        <p class="settings-card__note">History is stored in {DATA_FOLDER_TEXT}.</p>
      </section>
    </div>
  );
}
