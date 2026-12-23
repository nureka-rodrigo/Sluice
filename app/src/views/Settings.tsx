// The Settings screen, built from the parts in ../SettingsParts.
// A new setting: add one <SettingRow label helper> with its control as the child
// inside the card it belongs to. No new CSS is needed.
// A new area: add one <SettingsCard id title icon description>. Cards stack in
// one column, each the full width.
import { createEffect, createSignal, For, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { AppearanceIcon, BlockIcon, DataIcon, PowerIcon, ServiceIcon, UpdateIcon, WarningIcon } from "../icons";
import { Segmented, SettingRow, SettingsCard, Switch } from "../SettingsParts";
import AlertsCard from "./AlertsCard";
import DataPlanCard from "./DataPlanCard";
import { serviceTone } from "../serviceTone";
import {
  actionLabel,
  DATA_FOLDER_TEXT,
  elevatedAction,
  resultText,
  RETENTION_TEXT,
  serviceCard,
  startupNote,
  TRAY_HELPER,
  uninstallText,
  type ServiceAction,
} from "../settings";
import type { RateUnit } from "../format";
import { blockNewHelper, promptHelper, STOPPED_NOTE } from "../limits";
import ListsCard from "./ListsCard";
import ProfilesCard from "./ProfilesCard";
import WifiCard from "./WifiCard";
import { changeLimit, hasRules, limits, pending } from "../limitsStore";
import { chooseRateUnit, rateUnit } from "../rateUnitStore";
import type { ModeChoice } from "../look/look";
import { changeLook, look } from "../look/lookStore";
import { updateText } from "../update";
import { appVersion, autoCheck, checkNow, chooseAutoCheck, loadVersion, openReleasePage, updateCheck } from "../updateStore";
import type { Elevated, ElevatedAction, Prefs, ServiceState } from "../types";

interface Props {
  service: ServiceState | null;
  /** The elevated run in progress, if any: every button waits for it. */
  busy: ElevatedAction | null;
  last: { action: ServiceAction; result: Elevated } | null;
  /** False in a plain browser, where there is no service and no registry. */
  inTauri: boolean;
  onAction: (action: ElevatedAction, shown: ServiceAction) => void;
}

const UNITS: { value: RateUnit; label: string }[] = [
  { value: "bits", label: "Bits per second" },
  { value: "bytes", label: "Bytes per second" },
];

const THEMES: { value: ModeChoice; label: string }[] = [
  { value: "windows", label: "Follow Windows" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

/** Set up, Start and Stop are the main step. Repair is secondary. Uninstall is destructive. */
function buttonClass(a: ServiceAction): string {
  if (a === "uninstall") return "btn btn--danger settings-actions__end";
  if (a === "repair") return "btn btn--outlined";
  return "btn btn--tonal";
}

/** The Settings screen: the service, the theme, opening at sign-in, and where history lives. */
export default function Settings(props: Props) {
  const state = () => (props.inTauri ? props.service : null);
  const card = () => serviceCard(state());
  const busy = () => props.busy !== null;
  const message = () => {
    const l = props.last;
    return l ? resultText(l.action, l.result) : null;
  };
  const messageIsError = () => {
    const r = props.last?.result.result;
    return r === "failed" || r === "no_daemon_exe";
  };

  // Uninstall asks first, and keeps the history unless the box is ticked.
  let stateLine: HTMLParagraphElement | undefined;
  let uninstallBtn: HTMLButtonElement | undefined;
  let cancelBtn: HTMLButtonElement | undefined;
  let panel: HTMLDivElement | undefined;
  const [confirming, setConfirming] = createSignal(false);
  const [deleteHistory, setDeleteHistory] = createSignal(false);
  const closeConfirm = (focus?: HTMLElement) => {
    setConfirming(false);
    setDeleteHistory(false);
    focus?.focus();
  };
  const press = (a: ServiceAction) => {
    if (a === "uninstall") {
      setConfirming(true);
      queueMicrotask(() => cancelBtn?.focus());
    } else props.onAction(elevatedAction(a, false), a);
  };
  const remove = () => {
    props.onAction(elevatedAction("uninstall", deleteHistory()), "uninstall");
    closeConfirm(stateLine);
  };
  // The question only makes sense while Uninstall is on offer.
  createEffect(() => {
    if (confirming() && !card().actions.includes("uninstall")) {
      const hadFocus = panel?.contains(document.activeElement) ?? false;
      closeConfirm(hadFocus ? stateLine : undefined);
    }
  });

  // Open at sign-in: null until the first read, or in a browser.
  const [startup, setStartup] = createSignal<boolean | null>(null);
  const [startupUnread, setStartupUnread] = createSignal(false);
  const [writing, setWriting] = createSignal(false);
  const [startupError, setStartupError] = createSignal<string | null>(null);
  // Stay next to the clock: null until the first read, or in a browser.
  const [keepInTray, setKeepInTray] = createSignal<boolean | null>(null);
  const [trayError, setTrayError] = createSignal<string | null>(null);
  const [trayWriting, setTrayWriting] = createSignal(false);
  const toggleTray = (on: boolean, input: HTMLInputElement) => {
    const showReal = () => (input.checked = keepInTray() === true);
    if (trayWriting()) {
      showReal();
      return;
    }
    setTrayWriting(true);
    setTrayError(null);
    invoke<Prefs>("prefs_set_keep_in_tray", { on })
      .then((p) => setKeepInTray(p.keep_in_tray), (e) => {
        setTrayError(typeof e === "string" && e ? e : "Could not change the setting.");
      })
      .finally(() => {
        setTrayWriting(false);
        showReal();
      });
  };
  // The newer version to offer, once a check has found one.
  const newer = () => {
    const c = updateCheck();
    return c?.state === "available" ? c.version : null;
  };

  onMount(() => {
    if (!props.inTauri) return;
    // A version that cannot be read just leaves the line empty.
    loadVersion().catch(() => {});
    invoke<Prefs>("prefs_get").then(
      (p) => setKeepInTray(p.keep_in_tray),
      () => setTrayError("Could not read this setting."),
    );
    invoke<boolean>("autostart_state").then(setStartup, () => {
      setStartup(null);
      setStartupUnread(true);
    });
  });
  const toggleStartup = (on: boolean, input: HTMLInputElement) => {
    // The box always shows the real setting: a flip is undone until Windows confirms it.
    const showReal = () => (input.checked = startup() === true);
    if (writing()) {
      showReal();
      return;
    }
    setWriting(true);
    setStartupError(null);
    invoke<boolean>("autostart_set", { on })
      .then(setStartup, (e) => {
        setStartupError(typeof e === "string" && e ? e : "Could not change the setting.");
      })
      .finally(() => {
        setWriting(false);
        showReal();
      });
  };
  const startupProblem = () =>
    startupUnread() ? "Could not read this setting." : startupError();

  return (
    <div class="settings">
      <SettingsCard
        id="settings-service"
        title="Service"
        icon={<ServiceIcon size={24} />}
        description="The Sluice service watches network use for every app."
        class={busy() ? "is-busy" : undefined}
      >
        <SettingRow label="State">
          <p
            ref={stateLine}
            class={`status-pill status-pill--${serviceTone(state())}`}
            role="status"
            tabindex="-1"
          >
            <span class="status-pill__dot" aria-hidden="true" />
            <span class="visually-hidden">Service state: </span>
            {card().label}
          </p>
        </SettingRow>

        <Show when={card().actions.length > 0}>
          <div class="settings-actions">
            <For each={card().actions}>
              {(a) => (
                <button
                  type="button"
                  class={buttonClass(a)}
                  disabled={busy()}
                  onClick={() => press(a)}
                  ref={(el) => {
                    if (a === "uninstall") uninstallBtn = el;
                  }}
                  aria-expanded={a === "uninstall" ? confirming() : undefined}
                  aria-controls={a === "uninstall" ? "settings-uninstall-confirm" : undefined}
                >
                  {actionLabel(a)}
                </button>
              )}
            </For>
          </div>
        </Show>

        <Show when={hasRules()}>
          <p class="settings-note">{STOPPED_NOTE}</p>
        </Show>

        <div class="settings-status" role="status">
          <Show when={busy()}>
            <p class="settings-status__line">
              <svg class="spinner" width="20" height="20" viewBox="0 0 48 48" aria-hidden="true">
                <circle cx="24" cy="24" r="20" />
              </svg>
              Waiting for Windows.
            </p>
          </Show>
          <Show when={message()}>
            {(m) => (
              <p class="settings-status__line" classList={{ "settings-status__line--error": messageIsError() }}>
                {m()}
              </p>
            )}
          </Show>
        </div>

        <Show when={confirming()}>
          <div
            ref={panel}
            id="settings-uninstall-confirm"
            class="settings-confirm"
            role="group"
            aria-labelledby="settings-confirm-title"
            aria-describedby="settings-confirm-text"
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                closeConfirm(uninstallBtn);
              }
            }}
          >
            <WarningIcon class="settings-confirm__icon" size={24} />
            <div class="settings-confirm__body">
              <p id="settings-confirm-title" class="settings-confirm__title">Remove the Sluice service?</p>
              <p id="settings-confirm-text" class="settings-confirm__text">
                {uninstallText(hasRules())}
              </p>
              <label class="settings-check">
                <input
                  type="checkbox"
                  checked={deleteHistory()}
                  onChange={(e) => setDeleteHistory(e.currentTarget.checked)}
                />
                Also delete my history
              </label>
            </div>
            <div class="settings-confirm__actions">
              <button type="button" class="btn btn--outlined" ref={cancelBtn} onClick={() => closeConfirm(uninstallBtn)}>
                Cancel
              </button>
              <button type="button" class="btn btn--danger-filled" disabled={busy()} onClick={remove}>
                Remove
              </button>
            </div>
          </div>
        </Show>
      </SettingsCard>

      <SettingsCard
        id="settings-limits"
        title="Limits"
        icon={<BlockIcon size={24} />}
        description="Who may change limits, and what is blocked without asking."
      >
        <SettingRow
          label="Ask for admin approval to change limits"
          labelFor="settings-limit-prompt"
          helper={promptHelper(limits()?.prompt ?? true)}
          helperId="settings-limit-prompt-note"
          note={props.inTauri && limits() === null ? "Could not read this setting." : null}
          noteTone="error"
        >
          <Switch
            id="settings-limit-prompt"
            checked={limits()?.prompt ?? true}
            disabled={!props.inTauri || limits() === null || pending() !== null}
            describedBy="settings-limit-prompt-note"
            onChange={(on, input) => {
              // The switch moves once the service confirms.
              input.checked = limits()?.prompt ?? true;
              void changeLimit({ kind: "prompt", on }, "");
            }}
          />
        </SettingRow>
        <SettingRow
          label="Block new programs until you allow them"
          labelFor="settings-block-new"
          helper={blockNewHelper(limits()?.block_new_from)}
          helperId="settings-block-new-note"
        >
          <Switch
            id="settings-block-new"
            checked={limits()?.block_new ?? false}
            disabled={!props.inTauri || limits() === null || pending() !== null}
            describedBy="settings-block-new-note"
            onChange={(on, input) => {
              input.checked = limits()?.block_new ?? false;
              void changeLimit({ kind: "block_new", on }, "");
            }}
          />
        </SettingRow>
      </SettingsCard>

      <ProfilesCard inTauri={props.inTauri} />

      <SettingsCard
        id="settings-appearance"
        title="Appearance"
        icon={<AppearanceIcon size={24} />}
        description="How Sluice looks and how it writes speeds."
      >
        <SettingRow
          label="Theme"
          labelId="settings-theme"
          helper="Follow Windows matches your Windows colour mode."
        >
          <Segmented name="theme" labelledBy="settings-theme" options={THEMES} value={look().mode} onChange={(mode) => changeLook({ mode })} />
        </SettingRow>
        <SettingRow
          label="Speed units"
          labelId="settings-units"
          helper="Applies to every speed in Sluice. Amounts of data are always in bytes."
        >
          <Segmented name="units" labelledBy="settings-units" options={UNITS} value={rateUnit()} onChange={chooseRateUnit} />
        </SettingRow>
      </SettingsCard>

      <SettingsCard
        id="settings-startup"
        title="Startup"
        icon={<PowerIcon size={24} />}
        description="What Sluice does when you close it and when you sign in."
      >
        <SettingRow
          label="Keep running in the tray when closed"
          labelFor="settings-tray"
          helper={TRAY_HELPER}
          helperId="settings-tray-note"
          note={trayError()}
          noteTone="error"
        >
          <Switch
            id="settings-tray"
            checked={keepInTray() === true}
            disabled={!props.inTauri || keepInTray() === null}
            describedBy="settings-tray-note"
            onChange={toggleTray}
          />
        </SettingRow>
        <SettingRow
          label="Open Sluice when I sign in"
          labelFor="settings-autostart"
          helper={startupNote(keepInTray() ?? true)}
          helperId="settings-autostart-note"
          note={startupProblem()}
          noteTone="error"
        >
          <Switch
            id="settings-autostart"
            checked={startup() === true}
            disabled={!props.inTauri || startup() === null}
            describedBy="settings-autostart-note"
            onChange={toggleStartup}
          />
        </SettingRow>
      </SettingsCard>

      <DataPlanCard inTauri={props.inTauri} />

      <AlertsCard inTauri={props.inTauri} />
      <ListsCard inTauri={props.inTauri} />
      <WifiCard inTauri={props.inTauri} />

      <SettingsCard
        id="settings-data"
        title="Data"
        icon={<DataIcon size={24} />}
        description="Your history stays on this PC."
      >
        <SettingRow label="History kept" helper={RETENTION_TEXT} />
        <SettingRow label="Data folder" helper="Only administrators can open it.">
          <code class="settings-value">{DATA_FOLDER_TEXT}</code>
        </SettingRow>
      </SettingsCard>

      <SettingsCard
        id="settings-updates"
        title="Updates"
        icon={<UpdateIcon size={24} />}
        description="Sluice checks for updates only when you ask it to."
      >
        <SettingRow
          label="Version"
          helper={appVersion()}
          note={updateText(updateCheck())}
          noteTone={updateCheck()?.state === "failed" ? "error" : undefined}
        >
          <Show when={newer()}>
            {(version) => (
              <button type="button" class="btn btn--tonal" onClick={() => openReleasePage(version())}>
                Open download page
              </button>
            )}
          </Show>
          <button type="button" class="btn btn--outlined" disabled={!props.inTauri} onClick={() => void checkNow()}>
            Check for updates
          </button>
        </SettingRow>
        <SettingRow
          label="Check when Sluice opens"
          labelFor="settings-update-auto"
          helper="Asks GitHub for the newest version. Nothing else is sent."
          helperId="settings-update-auto-note"
        >
          <Switch
            id="settings-update-auto"
            checked={autoCheck()}
            disabled={!props.inTauri}
            describedBy="settings-update-auto-note"
            onChange={chooseAutoCheck}
          />
        </SettingRow>
      </SettingsCard>
    </div>
  );
}
