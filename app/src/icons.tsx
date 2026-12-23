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

/** Fewer rows: a funnel. */
export const FilterIcon = icon(() => <path d="M4 5h16l-6.2 7.3v5.2l-3.6 2v-7.2z" />);

/** The local network: one box above two others. */
export const NearbyIcon = icon(() => (
  <>
    <rect x="9" y="3" width="6" height="5" rx="1" />
    <rect x="3" y="16" width="6" height="5" rx="1" />
    <rect x="15" y="16" width="6" height="5" rx="1" />
    <path d="M12 8v4M6 16v-4h12v4" />
  </>
));

/** Listening: headphones. */
export const ListeningIcon = icon(() => (
  <>
    <path d="M4 15v-3a8 8 0 0 1 16 0v3" />
    <rect x="4" y="14" width="4" height="6" rx="1.5" />
    <rect x="16" y="14" width="4" height="6" rx="1.5" />
  </>
));

/** The way out: this PC, the router and the internet on one line. */
export const WayIcon = icon(() => (
  <>
    <circle cx="4.5" cy="12" r="2" />
    <circle cx="12" cy="12" r="2" />
    <circle cx="19.5" cy="12" r="2" />
    <path d="M6.5 12h3.5M14 12h3.5" />
  </>
));

/** A program that was not there before. */
export const NewAppIcon = icon(() => (
  <>
    <rect x="4" y="4" width="16" height="16" rx="4" />
    <path d="M12 8.5v7M8.5 12h7" />
  </>
));

/** Sent from this PC. */
export const UploadIcon = icon(() => <path d="M12 16V4M7 9l5-5 5 5M5 20h14" />);

/** Kept as sets, one on the other. */
export const SetsIcon = icon(() => <path d="M12 4l8.5 4.5L12 13 3.5 8.5zM4.5 13.5L12 17.5l7.5-4" />);

/** Windows asks first. */
export const ShieldIcon = icon(() => (
  <>
    <path d="M12 3l7.5 2.8v5.4c0 4.6-3 7.9-7.5 9.8-4.5-1.9-7.5-5.2-7.5-9.8V5.8z" />
    <path d="M9 11.8l2.2 2.2 4-4.2" />
  </>
));

/** A bell that does not ring. */
export const SilencedIcon = icon(() => (
  <>
    <path d="M6 17h12c-1.3-1.4-1.8-3-1.8-6.2a4.2 4.2 0 0 0-8.4 0C7.8 14 7.3 15.6 6 17zM10.5 20.5h3" />
    <path d="M4 4l16 16" />
  </>
));

export const MoreIcon = icon(() => (
  <>
    <circle cx="5" cy="12" r="1" fill="currentColor" stroke-width="1" />
    <circle cx="12" cy="12" r="1" fill="currentColor" stroke-width="1" />
    <circle cx="19" cy="12" r="1" fill="currentColor" stroke-width="1" />
  </>
));

/** What works in the background: a cog. */
export const ServiceIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="6" />
    <circle cx="12" cy="12" r="1.5" />
    <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.2 2.2M16.2 16.2l2.2 2.2M18.4 5.6l-2.2 2.2M7.8 16.2l-2.2 2.2" />
  </>
));

export const CupIcon = icon(() => (
  <>
    <path d="M5 9h11v6a4 4 0 0 1-4 4H9a4 4 0 0 1-4-4z" />
    <path d="M16 10.5h1.5a2.5 2.5 0 0 1 0 5H16M8.5 3.5v2M12.5 3.5v2" />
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
