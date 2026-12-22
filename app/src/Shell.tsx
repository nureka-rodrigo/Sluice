import type { JSX } from "solid-js";
import { Show } from "solid-js";
import AlertsDialog from "./AlertsDialog";
import { alerts, setAlertsOpen } from "./alertsStore";
import { collapsed, setCollapsed } from "./drawerStore";
import { lockdownText } from "./limits";
import { limits, lockdown, pending, setConfirmLockdown } from "./limitsStore";
import LockdownDialog from "./LockdownDialog";
import {
  AppsIcon,
  BellIcon,
  CutIcon,
  ConnectionsIcon,
  HeartIcon,
  HistoryIcon,
  LiveIcon,
  LogoIcon,
  MenuIcon,
  MoonIcon,
  SearchIcon,
  SettingsIcon,
  SunIcon,
} from "./icons";
import type { View } from "./store";
import Toast from "./Toast";
import { flipTheme, theme } from "./themeStore";

const SUPPORT_URL = "https://buymeacoffee.com/nureka.rodrigo";

const NAV: { view: View; label: string; Icon: typeof LiveIcon }[] = [
  { view: "live", label: "Live", Icon: LiveIcon },
  { view: "apps", label: "Apps", Icon: AppsIcon },
  { view: "connections", label: "Connections", Icon: ConnectionsIcon },
  { view: "traffic", label: "Traffic", Icon: HistoryIcon },
  { view: "settings", label: "Settings", Icon: SettingsIcon },
];

const TITLES: Record<View, string> = {
  live: "Dashboard",
  apps: "Apps",
  connections: "Connections",
  traffic: "Traffic",
  settings: "Settings",
};

/** What the top-bar search looks through on each screen. */
const SEARCH: Record<View, string> = {
  live: "Search apps",
  apps: "Search apps",
  connections: "Search apps, hosts or IPs",
  traffic: "Search apps, hosts or traffic types",
  settings: "Search",
};

interface Props {
  view: View;
  onView: (view: View) => void;
  query: string;
  onQuery: (query: string) => void;
  /** False in a plain browser, where the numbers are made up. */
  inTauri: boolean;
  onSupport: (e: MouseEvent) => void;
  children: JSX.Element;
}

/** The drawer, the top bar and the content area. */
export default function Shell(props: Props) {
  return (
    <div class="shell">
      <nav class="drawer" classList={{ "drawer--collapsed": collapsed() }} aria-label="Main">
        <div class="drawer__brand">
          <button
            type="button"
            class="icon-btn drawer__toggle"
            aria-label={collapsed() ? "Expand sidebar" : "Collapse sidebar"}
            aria-expanded={!collapsed()}
            onClick={() => setCollapsed(!collapsed())}
          >
            <MenuIcon size={24} />
          </button>
          <div class="brand">
            <LogoIcon class="brand__logo" size={30} />
            <span class="brand__name">Sluice</span>
          </div>
        </div>

        {NAV.map((n) => (
          <button
            type="button"
            class="nav-item"
            title={n.label}
            aria-label={n.label}
            aria-current={props.view === n.view ? "page" : undefined}
            onClick={() => props.onView(n.view)}
          >
            <n.Icon size={24} />
            <span class="drawer__label">{n.label}</span>
          </button>
        ))}

        <div class="drawer__spacer" />

        <a
          class="nav-item"
          href={SUPPORT_URL}
          target="_blank"
          rel="noopener"
          title="Support Sluice"
          aria-label="Support Sluice"
          onClick={props.onSupport}
        >
          <HeartIcon size={24} />
          <span class="drawer__label">Support Sluice</span>
        </a>
      </nav>

      <div class="main">
        <header class="top-bar">
          <h1 class="top-bar__title">{TITLES[props.view]}</h1>
          <label class="search">
            <SearchIcon size={20} />
            <input
              type="search"
              placeholder={SEARCH[props.view]}
              aria-label={SEARCH[props.view]}
              value={props.query}
              disabled={props.view === "settings"}
              onInput={(e) => props.onQuery(e.currentTarget.value)}
            />
          </label>
          <div class="top-bar__end">
            <Show when={!props.inTauri}>
              <span class="chip" title="Not connected to the Sluice service. These numbers are made up.">
                demo data
              </span>
            </Show>
            <Show when={!lockdownText(lockdown())}>
              <button
                type="button"
                class="icon-btn"
                aria-label="Cut off all network access"
                title="Cut off all network access"
                aria-haspopup="dialog"
                disabled={limits() === null || pending() !== null}
                onClick={() => setConfirmLockdown(true)}
              >
                <CutIcon size={24} />
              </button>
            </Show>
            <button
              type="button"
              class="icon-btn bell"
              aria-label={alerts().length > 0 ? `Alerts, ${alerts().length}` : "Alerts"}
              aria-haspopup="dialog"
              onClick={() => setAlertsOpen(true)}
            >
              <BellIcon size={24} />
              <Show when={alerts().length > 0}>
                <span class="bell__count" aria-hidden="true">{alerts().length > 99 ? "99+" : alerts().length}</span>
              </Show>
            </button>
            <button
              type="button"
              class="icon-btn"
              aria-label={theme() === "dark" ? "Switch to light theme" : "Switch to dark theme"}
              onClick={flipTheme}
            >
              <Show when={theme() === "dark"} fallback={<MoonIcon size={24} />}>
                <SunIcon size={24} />
              </Show>
            </button>
          </div>
        </header>
        <main class="content">{props.children}</main>
      </div>
      <AlertsDialog />
      <LockdownDialog />
      <Toast />
    </div>
  );
}
