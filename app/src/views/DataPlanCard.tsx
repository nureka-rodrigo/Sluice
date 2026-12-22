// The data plan on the Settings screen.
import { createSignal, For, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { DataIcon } from "../icons";
import { allowanceText, parseAllowance } from "../plan";
import { rereadPlanStatus } from "../planStore";
import { SettingRow, SettingsCard, Switch } from "../SettingsParts";
import type { Plan, Prefs } from "../types";

const DAYS = Array.from({ length: 31 }, (_, i) => i + 1);
const HOURS = Array.from({ length: 24 }, (_, i) => i);

export default function DataPlanCard(props: { inTauri: boolean }) {
  // `null` until the first read, and in a plain browser.
  const [plan, setPlan] = createSignal<Plan | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [allowanceError, setAllowanceError] = createSignal<string | null>(null);
  const [typed, setTyped] = createSignal("");
  // Only the newest save may put things back.
  let latest = 0;

  const show = (p: Plan) => {
    setPlan(p);
    setTyped(allowanceText(p.allowance_bytes));
  };
  const load = () =>
    invoke<Prefs>("prefs_get").then(
      (p) => show(p.plan),
      () => setError("Could not read this setting."),
    );
  onMount(() => {
    if (props.inTauri) void load();
  });

  const save = (change: Partial<Plan>) => {
    const now = plan();
    if (!now) return;
    const next = { ...now, ...change };
    const mine = ++latest;
    setPlan(next);
    setError(null);
    invoke("prefs_set_plan", { plan: next }).then(
      () => rereadPlanStatus(props.inTauri),
      (e) => {
        if (mine !== latest) return;
        setError(typeof e === "string" && e ? e : "Could not change the setting.");
        // Show what is really saved.
        void load();
      },
    );
  };

  const saveAllowance = () => {
    const bytes = parseAllowance(typed());
    setAllowanceError(bytes === null ? "Type a number of GB from 0.1 to 1000000." : null);
    if (bytes !== null) save({ allowance_bytes: bytes });
  };

  // Left, right, up and down move as the grid is drawn: a select only steps
  // to the next and previous option.
  const gridKeys = (columns: number) => (e: KeyboardEvent) => {
    const option = e.target;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -columns, ArrowDown: columns }[e.key];
    if (step === undefined || !(option instanceof HTMLOptionElement)) return;
    e.preventDefault();
    option.closest("select")?.options[option.index + step]?.focus();
  };

  return (
    <SettingsCard
      id="settings-plan"
      title="Data plan"
      icon={<DataIcon size={24} />}
      description="A monthly allowance, with a warning before you reach it."
    >
      <SettingRow
        label="Track a data plan"
        labelFor="settings-plan-on"
        helper="Counts internet traffic, not your local network. Warns at 50%, 80% and 100% while Sluice is open or in the tray."
        helperId="settings-plan-on-note"
        note={error()}
        noteTone="error"
      >
        <Switch
          id="settings-plan-on"
          checked={plan()?.enabled ?? false}
          disabled={plan() === null}
          describedBy="settings-plan-on-note"
          onChange={(enabled) => save({ enabled })}
        />
      </SettingRow>
      <Show when={plan()?.enabled ? plan() : null}>
        {(p) => (
          <>
            <SettingRow
              label="Allowance"
              labelFor="settings-plan-allowance"
              helper="1 GB is 1,000 MB, as most providers count it."
              helperId="settings-plan-allowance-help"
              note={allowanceError()}
              noteId="settings-plan-allowance-error"
              noteTone="error"
            >
              <span class="settings-field">
                <input
                  id="settings-plan-allowance"
                  class="settings-input"
                  type="text"
                  inputmode="decimal"
                  autocomplete="off"
                  value={typed()}
                  aria-invalid={parseAllowance(typed()) === null}
                  aria-describedby="settings-plan-allowance-help settings-plan-allowance-error"
                  onInput={(e) => setTyped(e.currentTarget.value)}
                  onChange={saveAllowance}
                />
                <span>GB</span>
              </span>
            </SettingRow>
            <SettingRow label="Resets on day" labelFor="settings-plan-day" helper="In a shorter month it resets on the last day.">
              <select
                id="settings-plan-day"
                class="settings-input settings-input--days"
                onKeyDown={gridKeys(7)}
                onChange={(e) => save({ reset_day: Number(e.currentTarget.value) })}
              >
                <For each={DAYS}>{(d) => <option value={d} selected={d === p().reset_day}>{d}</option>}</For>
              </select>
            </SettingRow>
            <SettingRow label="Resets at" labelFor="settings-plan-hour">
              <select
                id="settings-plan-hour"
                class="settings-input settings-input--hours"
                onKeyDown={gridKeys(4)}
                onChange={(e) => save({ reset_hour: Number(e.currentTarget.value) })}
              >
                <For each={HOURS}>
                  {(h) => <option value={h} selected={h === p().reset_hour}>{`${String(h).padStart(2, "0")}:00`}</option>}
                </For>
              </select>
            </SettingRow>
          </>
        )}
      </Show>
    </SettingsCard>
  );
}
