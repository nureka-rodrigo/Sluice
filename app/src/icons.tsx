// The icons of the window: a 24 px grid and 2 px round strokes, in the colour of the text beside them.
import type { JSX } from "solid-js";
import type { Screen } from "./screens";

type IconProps = { class?: string; size?: number };

function icon(children: () => JSX.Element) {
  return (props: IconProps): JSX.Element => (
    <svg
      class={props.class}
      width={props.size ?? 24}
      height={props.size ?? 24}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      {children()}
    </svg>
  );
}

/** The Live screen: a pulse line, for traffic as it happens. */
export const LiveIcon = icon(() => <path d="M2 12h4l3-8 6 16 3-8h4" />);

/** The Connections screen: two nodes joined by a link. */
export const ConnectionsIcon = icon(() => (
  <>
    <circle cx="5.5" cy="6.5" r="2.5" />
    <circle cx="18.5" cy="17.5" r="2.5" />
    <path d="M8 6.5h5a3 3 0 0 1 0 6h-2a3 3 0 0 0 0 6h5.5" />
  </>
));

/** The History screen: a clock face with its hand turned back. */
export const HistoryIcon = icon(() => (
  <>
    <path d="M3 12a9 9 0 1 0 3-6.7" />
    <path d="M3 4v4.5h4.5" />
    <path d="M12 7.5V12l3 2" />
  </>
));

/** The Limits screen: a gate, half down, with water going under it. */
export const LimitsIcon = icon(() => (
  <>
    <path d="M4 3v18M20 3v18" />
    <path d="M8 3h8v9H8z" />
    <path d="M8 18c1.300-1.200 2.700-1.200 4 0s2.700 1.200 4 0" />
  </>
));

/** The bank beside the wall. */
export const BankIcon = icon(() => (
  <>
    <rect x="3" y="4.500" width="18" height="15" rx="2" />
    <path d="M14.500 4.500v15M17.500 8.500h.500M17.500 12h.500M17.500 15.500h.500" />
  </>
));

/** The Log screen: lines, each with its moment. */
export const LogIcon = icon(() => <path d="M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01" />);

/** Settings: three sliders. */
export const SettingsIcon = icon(() => (
  <>
    <path d="M4 6h8M18 6h2M4 12h2M12 12h8M4 18h10M20 18h0" />
    <circle cx="15" cy="6" r="2" />
    <circle cx="9" cy="12" r="2" />
    <circle cx="17" cy="18" r="2" />
  </>
));

export const SearchIcon = icon(() => (
  <>
    <circle cx="11" cy="11" r="7" />
    <path d="M21 21l-4.3-4.3" />
  </>
));

export const WarningIcon = icon(() => (
  <>
    <path d="M12 3l10 18H2z" />
    <path d="M12 10v5M12 18h.01" />
  </>
));

/** Not let through. */
export const BlockIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="8" />
    <path d="M6.4 6.4l11.2 11.2" />
  </>
));
export const WifiIcon = icon(() => (
  <>
    <path d="M4 10a12 12 0 0 1 16 0M7 13.5a7.5 7.5 0 0 1 10 0M10 17a3 3 0 0 1 4 0" />
    <path d="M12 20h.01" />
  </>
));
export const GlobeIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18" />
  </>
));

/** A chevron pointing down: an open group. Turn it to point right for a closed one. */
export const ChevronIcon = icon(() => <path d="M6 9l6 6 6-6" />);

export const CloseIcon = icon(() => <path d="M6 6l12 12M18 6L6 18" />);

/** A circle half filled: light and dark. */
export const AppearanceIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" />
  </>
));

/** What stands for each screen where its name has no room. */
export const SCREEN_ICONS: Record<Screen, typeof LiveIcon> = {
  now: LiveIcon,
  history: HistoryIcon,
  connections: ConnectionsIcon,
  limits: LimitsIcon,
  log: LogIcon,
  settings: SettingsIcon,
};
