// The window: the bar at the top, what needs attention, and the screen below.
import { For, Show, type JSX } from "solid-js";
import { news } from "./alertsStore";
import AppPage from "./AppPage";
import { CutOffQuestion } from "./CutOff";
import Find from "./Find";
import { AppearanceIcon, BankIcon, SCREEN_ICONS } from "./icons";
import { limits } from "./limitsStore";
import LookPanel from "./LookPanel";
import Message from "./Message";
import { covered, fold, folds, go, iconsOnly, lookOpen, opened, screen, setLookOpen, watchBank } from "./place";
import { SCREENS, type Screen } from "./screens";
import Strip from "./Strip";

/** The number beside a screen, and what it counts. */
const COUNTS: Partial<Record<Screen, { of: () => number; what: string }>> = {
  limits: { of: () => limits()?.rules.length ?? 0, what: "set" },
  log: { of: () => news().length, what: "new" },
};

export default function Shell(props: { children: JSX.Element }) {
  watchBank();
  return (
    <div class="win" classList={{ "win--icons": iconsOnly(), "win--covered": covered() }}>
      <header class="bar">
        <div class="bar__water">
          <span class="bar__brand">Sluice</span>
          <nav class="bar__screens" aria-label="Screens">
            <For each={SCREENS}>
              {(s) => {
                const Icon = SCREEN_ICONS[s.screen];
                const count = () => COUNTS[s.screen]?.of() ?? 0;
                const counted = () => (count() > 99 ? "99+" : count());
                return (
                  <button
                    type="button"
                    class="tab"
                    aria-current={screen() === s.screen ? "page" : undefined}
                    aria-label={count() > 0 ? `${s.label} ${counted()} ${COUNTS[s.screen]?.what}` : s.label}
                    title={s.label}
                    onClick={() => go(s.screen)}
                  >
                    <Icon class="tab__icon" size={20} />
                    <span class="tab__label">{s.label}</span>
                    <Show when={count() > 0}>
                      {" "}
                      <span class="tab__count">{counted()}</span>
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
              aria-label={iconsOnly() ? "Show in full" : "Show only icons"}
              title={iconsOnly() ? "Show in full" : "Show only icons"}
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
