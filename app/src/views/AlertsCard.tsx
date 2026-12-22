// Which alerts notify, and the apps that were silenced, on the Settings screen.
import { createSignal, For, onMount } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { mutedName } from "../alerts";
import { muted, unmuteProgram } from "../alertsStore";
import { BellIcon } from "../icons";
import { SettingRow, SettingsCard, Switch } from "../SettingsParts";
import type { Prefs } from "../types";

type Notify = Pick<Prefs, "notify_new_app" | "notify_upload" | "notify_system" | "notify_device" | "notify_weekly">;

const SWITCHES: { key: keyof Notify; id: string; label: string; helper: string }[] = [
  {
    key: "notify_new_app",
    id: "settings-alert-new",
    label: "New app online",
    helper: "When a program uses the internet for the first time.",
  },
  {
    key: "notify_upload",
    id: "settings-alert-upload",
    label: "Unusual upload",
    helper: "When an app sends far more than it usually does: at least 100 MB in 10 minutes.",
  },
  {
    key: "notify_system",
    id: "settings-alert-system",
    label: "Network settings changed",
    helper: "When a DNS server, proxy or hosts file line appears that this PC has not had before.",
  },
  {
    key: "notify_device",
    id: "settings-alert-device",
    label: "New device on your network",
    helper: "On a network Windows marks as private, after a day of learning what is on it.",
  },
  {
    key: "notify_weekly",
    id: "settings-alert-weekly",
    label: "Weekly summary",
    helper: "Once a week: last week's internet use and the apps that used the most.",
  },
];

export default function AlertsCard(props: { inTauri: boolean }) {
  // `null` until the first read, and in a plain browser.
  const [notify, setNotify] = createSignal<Notify | null>(null);
  const [error, setError] = createSignal<string | null>(null);

  const load = () =>
    invoke<Prefs>("prefs_get").then(
      (p) => setNotify(p),
      () => setError("Could not read these settings."),
    );
  onMount(() => {
    if (props.inTauri) void load();
  });

  const save = (change: Partial<Notify>) => {
    const now = notify();
    if (!now) return;
    const next = { ...now, ...change };
    setNotify(next);
    setError(null);
    invoke("prefs_set_notify", {
      newApp: next.notify_new_app,
      upload: next.notify_upload,
      system: next.notify_system,
      device: next.notify_device,
      weekly: next.notify_weekly,
    }).catch((e) => {
      setError(typeof e === "string" && e ? e : "Could not change the setting.");
      // Show what is really saved.
      void load();
    });
  };

  return (
    <SettingsCard
      id="settings-alerts"
      title="Notifications"
      icon={<BellIcon size={24} />}
      description="Shown while Sluice is open or in the tray. Every alert is also listed under the bell."
    >
      <For each={SWITCHES}>
        {(s, i) => (
          <SettingRow
            label={s.label}
            labelFor={s.id}
            helper={s.helper}
            helperId={`${s.id}-note`}
            note={i() === 0 ? error() : null}
            noteTone="error"
          >
            <Switch
              id={s.id}
              checked={notify()?.[s.key] ?? s.key !== "notify_device"}
              disabled={notify() === null}
              describedBy={`${s.id}-note`}
              onChange={(on) => save({ [s.key]: on })}
            />
          </SettingRow>
        )}
      </For>
      <For each={muted()}>
        {(program) => (
          <SettingRow label={mutedName(program)} helper={<span title={program}>No warnings about its uploads.</span>}>
            <button
              type="button"
              class="btn btn--outlined"
              aria-label={`Warn again: ${mutedName(program)}`}
              onClick={() => void unmuteProgram(program)}
            >
              Warn again
            </button>
          </SettingRow>
        )}
      </For>
    </SettingsCard>
  );
}
