import type { JSX } from "solid-js";
import { Show } from "solid-js";
import { formatBytes, formatPct } from "./format";
import { AppsIcon, HeartIcon, LiveIcon, LogoIcon, MoonIcon, SearchIcon, ShieldIcon, SunIcon } from "./icons";
import type { View } from "./store";
import { flipTheme, theme } from "./themeStore";
import type { DaemonStats } from "./types";

const SUPPORT_URL = "https://buymeacoffee.com/nureka.rodrigo";

const NAV: { view: View; label: string; Icon: typeof LiveIcon }[] = [
  { view: "live", label: "Live", Icon: LiveIcon },
  { view: "apps", label: "Apps", Icon: AppsIcon },
];

const TITLES: Record<View, string> = { live: "Dashboard", apps: "Apps" };

interface Props {
  view: View;
  onView: (view: View) => void;
  query: string;
  onQuery: (query: string) => void;
  /** False in a plain browser, where the numbers are made up. */
  inTauri: boolean;
  /** Daemon self-stats for the trust card's last line; null while not connected. */
  daemon: DaemonStats | null;
  onSupport: (e: MouseEvent) => void;
  children: JSX.Element;
}

/** The drawer, the top bar and the content area. */
export default function Shell(props: Props) {
  return (
    <div class="shell">
      <nav class="drawer" aria-label="Main">
        <div class="drawer__brand">
          <LogoIcon class="drawer__logo" size={30} />
          <span class="drawer__label drawer__name">Sluice</span>
        </div>

        {NAV.map((n) => (
          <button
            type="button"
            class="nav-item"
            aria-label={n.label}
            aria-current={props.view === n.view ? "page" : undefined}
            onClick={() => props.onView(n.view)}
          >
            <n.Icon size={24} />
            <span class="drawer__label">{n.label}</span>
          </button>
        ))}

        <div class="drawer__spacer" />

        <div class="trust">
          <div class="trust__title">
            <ShieldIcon size={16} />
            Local only
          </div>
          <p class="trust__text">No telemetry, no account.</p>
          <Show when={props.daemon}>
            {(d) => (
              <div class="trust__stats">
                <span>sluiced</span>
                <span>{formatBytes(d().mem_bytes)} · {formatPct(d().cpu_pct)} CPU</span>
              </div>
            )}
          </Show>
        </div>

        <a
          class="nav-item"
          href={SUPPORT_URL}
          target="_blank"
          rel="noopener"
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
              placeholder="Search apps"
              aria-label="Search apps"
              value={props.query}
              onInput={(e) => props.onQuery(e.currentTarget.value)}
            />
          </label>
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
          <Show when={!props.inTauri}>
            <span class="chip" title="Not connected to the Sluice service; these numbers are made up">
              demo data
            </span>
          </Show>
        </header>
        <main class="content">{props.children}</main>
      </div>
    </div>
  );
}
