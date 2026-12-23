// The window: the bar at the top, what needs attention, and the screen below.
import { For, Show, type JSX } from "solid-js";
import { news } from "./alertsStore";
import AppPage from "./AppPage";
import { CutOffQuestion } from "./CutOff";
import Find from "./Find";
import { AppearanceIcon, BankIcon, ConnectionsIcon, HistoryIcon, LimitsIcon, LiveIcon, LogIcon, SettingsIcon } from "./icons";
import { limits } from "./limitsStore";
import LookPanel from "./LookPanel";
import Message from "./Message";
import { covered, fold, folds, go, iconsOnly, lookOpen, opened, screen, setLookOpen, type Screen } from "./place";
import Strip from "./Strip";

interface Entry {
  screen: Screen;
  label: string;
  Icon: typeof LiveIcon;
  /** A number beside it, and what it counts. */
  count?: () => number;
  counts?: string;
}

const SCREENS: Entry[] = [
  { screen: "now", label: "Now", Icon: LiveIcon },
  { screen: "history", label: "History", Icon: HistoryIcon },
  { screen: "connections", label: "Connections", Icon: ConnectionsIcon },
  { screen: "limits", label: "Limits", Icon: LimitsIcon, count: () => limits()?.rules.length ?? 0, counts: "set" },
  { screen: "log", label: "Log", Icon: LogIcon, count: () => news().length, counts: "new" },
  { screen: "settings", label: "Settings", Icon: SettingsIcon },
];

export default function Shell(props: { children: JSX.Element }) {
  return (
    <div class="win" classList={{ "win--icons": iconsOnly(), "win--covered": covered() }}>
      <header class="bar">
        <div class="bar__water">
          <span class="bar__brand">Sluice</span>
          <nav class="bar__screens" aria-label="Screens">
            <For each={SCREENS}>
              {(s) => {
                const count = () => s.count?.() ?? 0;
                return (
                  <button
                    type="button"
                    class="tab"
                    aria-current={screen() === s.screen ? "page" : undefined}
                    aria-label={count() > 0 ? `${s.label}, ${count()} ${s.counts}` : s.label}
                    title={s.label}
                    onClick={() => go(s.screen)}
                  >
                    <s.Icon class="tab__icon" size={20} />
                    <span class="tab__label">{s.label}</span>
                    <Show when={count() > 0}>
                      <span class="tab__count">{count() > 99 ? "99+" : count()}</span>
                    </Show>
                  </button>
                );
              }}
            </For>
          </nav>
          <button type="button" class="tab bar__look" aria-label="Look" title="Look" aria-expanded={lookOpen()} onClick={() => setLookOpen(!lookOpen())}>
            <AppearanceIcon class="tab__icon" size={20} />
            <span class="tab__label">Look</span>
          </button>
        </div>
        <div class="bar__bank onland" inert={covered()}>
          <Find />
          <Show when={folds()}>
            <button
              type="button"
              class="plain bar__fold"
              aria-label={iconsOnly() ? "Show names" : "Show only icons"}
              title={iconsOnly() ? "Show names" : "Show only icons"}
              onClick={() => fold(!iconsOnly())}
            >
              <BankIcon size={20} />
            </button>
          </Show>
        </div>
      </header>
      <Strip />
      <main class="screen">{props.children}</main>
      <Show when={opened()} keyed>
        {(o) => <AppPage app={o.app} name={o.name} />}
      </Show>
      <Show when={lookOpen()}>
        <LookPanel />
      </Show>
      <Message />
      <CutOffQuestion />
    </div>
  );
}
