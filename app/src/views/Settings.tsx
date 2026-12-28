// What is set once and then left alone. How Sluice looks has a panel of its own, and what goes with a
// screen is on the bank of that screen.
import { invoke } from "@tauri-apps/api/core";
import { createResource, createSignal, onMount, Show } from "solid-js";
import { BedNote } from "../Bed";
import { CupIcon } from "../icons";
import { limits, refreshLimits } from "../limitsStore";
import ListSettings from "../ListSettings";
import { themeWords } from "../look/look";
import { look, shown } from "../look/lookStore";
import Matter, { Item, One, shows } from "../Matter";
import { query, setLookOpen } from "../place";
import PlanSettings from "../PlanSettings";
import { keepInTray, prefs, prefsTrouble, readPrefs, saveNotify, type Notify } from "../prefsStore";
import ServicePane from "../ServicePane";
import { BESIDE, SETTINGS, type SettingId } from "../settingList";
import { PLATFORM } from "../platform";
import { RETENTION_TEXT, startupNote, TRAY_HELPER } from "../settings";
import Split, { Pane, Sign } from "../Split";
import ThemePicture from "../ThemePicture";
import { showToast } from "../toastStore";
import Toggle from "../Toggle";
import { updateText } from "../update";
import { appVersion, autoCheck, checkNow, chooseAutoCheck, loadVersion, openReleasePage, updateCheck } from "../updateStore";
import WifiSettings from "../WifiSettings";

/** Those that are narrowed by what is looked for. */
const HERE = (Object.keys(SETTINGS) as SettingId[]).filter((id) => ["settings", "look"].includes(SETTINGS[id].where) && !BESIDE.includes(id));

export default function Settings() {
  onMount(() => void readPrefs());
  return (
    <Split
      title="Settings"
      bank={
        <>
          <ServicePane />
          <Pane title={SETTINGS.support.label} setting="support">
            <Sign icon={CupIcon} name={SETTINGS.support.label} />
            <p class="note">Sluice is free and open source, with no ads, telemetry or account. If it helps you, you can support its development.</p>
            <button type="button" class="link" onClick={() => invoke("open_support_page").catch(() => showToast("Could not open the browser.", "error"))}>
              Buy the developer a coffee
            </button>
          </Pane>
        </>
      }
    >
      <div class="matters">
        <Matter title="Look">
          <div class="looks">
            <ThemePicture palette={shown().palette} />
            <Item name={themeWords(look())} note="Colours, picture, font, text size, spacing and motion, and how speeds are written.">
              <button type="button" class="do" onClick={() => setLookOpen(true)}>
                Change the look
              </button>
            </Item>
          </div>
        </Matter>
        <Window />
        <Notifications />
        <PlanSettings />
        <WifiSettings />
        <ListSettings />
        <Matter title="Your history" setting="kept">
          <p class="note">
            {RETENTION_TEXT} It stays on this PC, in {PLATFORM.dataFolder}, which {PLATFORM.dataReaders} can open.
          </p>
        </Matter>
        <Updates />
      </div>
      <Show when={!HERE.some(shows)}>
        <BedNote text={`No setting here matches “${query().trim()}”.`} />
      </Show>
    </Split>
  );
}

function Window() {
  // `null` until it is read.
  const [startup, setStartup] = createSignal<boolean | null>(null);
  const [trouble, setTrouble] = createSignal<string | null>(null);
  onMount(() => invoke<boolean>("autostart_state").then(setStartup, () => setTrouble("Could not read this setting.")));
  const openAtSignIn = async (on: boolean) => {
    setTrouble(null);
    try {
      setStartup(await invoke<boolean>("autostart_set", { on }));
    } catch (e) {
      setTrouble(typeof e === "string" && e ? e : "Could not change the setting.");
    }
  };
  // Until it is known, as if it were there.
  const [tray] = createResource(() => invoke<boolean>("tray_is_there").catch(() => true), { initialValue: true });
  return (
    <Matter title="Window">
      <One setting="tray">
        <Toggle
          label={SETTINGS.tray.label}
          note={tray() ? TRAY_HELPER : PLATFORM.noTray}
          trouble={prefsTrouble("tray")}
          checked={prefs()?.keep_in_tray === true}
          disabled={prefs() === null}
          onChange={(on) => void keepInTray(on)}
        />
      </One>
      <One setting="autostart">
        <Toggle
          label={SETTINGS.autostart.label}
          note={startupNote(tray() && (prefs()?.keep_in_tray ?? true))}
          trouble={trouble()}
          checked={startup() === true}
          disabled={startup() === null}
          onChange={(on) => void openAtSignIn(on)}
        />
      </One>
    </Matter>
  );
}

function Notifications() {
  return (
    <Matter title="Notifications" setting="notifications">
      <p class="note">
        {PLATFORM.Desktop} shows these while Sluice is open or next to the clock. The log has every alert, whatever is chosen here.
        <Show when={prefsTrouble("notify")}>{(t) => <strong role="status"> {t()}</strong>}</Show>
      </p>
      <Notice setting="new_app" kept="notify_new_app" note="When a program uses the internet for the first time." />
      <Notice setting="upload" kept="notify_upload" note="When an app sends far more than it usually does, and at least 100 MB in 10 minutes." />
      <Notice setting="system" kept="notify_system" note="When a DNS server, a proxy or a line in the hosts file appears that this PC has not had before." />
      <Notice setting="device" kept="notify_device" note={PLATFORM.privateNetwork} />
      <Show when={PLATFORM.asksOwnNetwork}>
        <OwnNetwork />
      </Show>
      <Notice setting="weekly" kept="notify_weekly" note="Once a week, what you used last week and which apps used the most." />
    </Matter>
  );
}

/** Which networks are the user's own. Only the one in use can be marked. */
function OwnNetwork() {
  const [trouble, setTrouble] = createSignal<string | null>(null);
  const name = () => limits()?.network;
  const mark = async (own: boolean) => {
    setTrouble(null);
    await invoke("own_network_set", { own }).catch(() => setTrouble("Could not change the setting."));
    await refreshLimits();
  };
  return (
    <One setting="device">
      <Toggle
        label="This is my own network"
        note={name() ? `You are on ${name()} now. Leave this off where strangers come and go.` : "Join a network to mark it as your own."}
        trouble={trouble()}
        checked={limits()?.own_network === true}
        disabled={typeof limits()?.own_network !== "boolean"}
        onChange={(own) => void mark(own)}
      />
    </One>
  );
}

function Notice(props: { setting: SettingId; kept: Notify; note: string }) {
  return (
    <One setting={props.setting}>
      <Toggle
        label={SETTINGS[props.setting].label}
        note={props.note}
        checked={prefs()?.[props.kept] === true}
        disabled={prefs() === null}
        onChange={(on) => void saveNotify({ [props.kept]: on })}
      />
    </One>
  );
}

function Updates() {
  // A version that cannot be read only leaves it out.
  onMount(() => loadVersion().catch(() => {}));
  /** The newer version, once a check has found one. */
  const newer = () => {
    const c = updateCheck();
    return c?.state === "available" ? c.version : null;
  };
  return (
    <Matter title="Updates" setting="update">
      <Item name={`Sluice ${appVersion() ?? ""}`} note={<span role="status">{updateText(updateCheck())}</span>}>
        <button type="button" class="do" onClick={() => void checkNow()}>
          Check for updates
        </button>
        <Show when={newer()}>
          {(version) => (
            <button type="button" class="do do--main" onClick={() => openReleasePage(version())}>
              Open the download page
            </button>
          )}
        </Show>
      </Item>
      <Toggle
        label="Check when Sluice opens"
        note="Asks GitHub for the newest version. Nothing else is sent."
        checked={autoCheck()}
        onChange={chooseAutoCheck}
      />
    </Matter>
  );
}
