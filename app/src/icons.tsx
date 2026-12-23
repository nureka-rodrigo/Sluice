// Sluice's icon set, taken from the dashboard design
// (docs/design/2026-12-17-dashboard-mockup.png): a 24 px grid, 2 px round
// strokes, drawn in `currentColor`. Add new glyphs here in the same style.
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

/** The Sluice mark: a signal over a post. */
export const LogoIcon = icon(() => (
  <>
    <path d="M2 12a10 10 0 0 1 20 0" />
    <path d="M6 12a6 6 0 0 1 12 0" />
    <circle cx="12" cy="12" r="1.5" />
    <path d="M12 14v7" />
  </>
));

/** The Live screen: a pulse line, for traffic as it happens. */
export const LiveIcon = icon(() => <path d="M2 12h4l3-8 6 16 3-8h4" />);

/** The Apps screen, and a generic app when an executable has no icon of its own. */
export const AppsIcon = icon(() => (
  <>
    <rect x="3" y="3" width="7" height="7" rx="1" />
    <rect x="14" y="3" width="7" height="7" rx="1" />
    <rect x="3" y="14" width="7" height="7" rx="1" />
    <rect x="14" y="14" width="7" height="7" rx="1" />
  </>
));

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

export const HeartIcon = icon(() => (
  <path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.6A4 4 0 0 1 19 10c0 5.6-7 10-7 10z" />
));

/** Shown in dark mode: press to switch to light. */
export const SunIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41" />
  </>
));

/** Shown in light mode: press to switch to dark. */
export const MoonIcon = icon(() => <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />);

export const WarningIcon = icon(() => (
  <>
    <path d="M12 3l10 18H2z" />
    <path d="M12 10v5M12 18h.01" />
  </>
));

/** An arrow down: download. */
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
export const PulseIcon = icon(() => <path d="M3 12h4l2-6 4 12 2-6h6" />);
export const ProfileIcon = icon(() => (
  <>
    <path d="M12 4l8 4-8 4-8-4 8-4z" />
    <path d="M4 12l8 4 8-4" />
    <path d="M4 16l8 4 8-4" />
  </>
));
export const BellIcon = icon(() => (
  <>
    <path d="M6 16v-5a6 6 0 0 1 12 0v5l2 2H4l2-2z" />
    <path d="M10 21h4" />
  </>
));
/** A globe struck through: the network cut off. */
export const CutIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18" />
    <path d="M4 4l16 16" />
  </>
));
export const DownIcon = icon(() => <path d="M12 4v14M6 12l6 6 6-6" />);

/** An arrow up: upload. */
export const UpIcon = icon(() => <path d="M12 20V6M6 12l6-6 6 6" />);

/** A stack of disks: data moved. */
export const DataIcon = icon(() => (
  <>
    <ellipse cx="12" cy="5" rx="8" ry="3" />
    <path d="M4 5v14c0 1.7 3.6 3 8 3s8-1.3 8-3V5M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3" />
  </>
));

/** Corners pointing outward: open the chart large. */
export const ExpandIcon = icon(() => <path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7" />);

/** A tick: a filter chip that is on. */
export const CheckIcon = icon(() => <path d="M5 12.5l4.5 4.5L19 7.5" />);

/** A chevron pointing down: an open group. Turn it to point right for a closed one. */
export const ChevronIcon = icon(() => <path d="M6 9l6 6 6-6" />);

export const CloseIcon = icon(() => <path d="M6 6l12 12M18 6L6 18" />);

/** A server: the Sluice service. */
export const ServiceIcon = icon(() => (
  <>
    <rect x="3" y="4" width="18" height="7" rx="2" />
    <rect x="3" y="13" width="18" height="7" rx="2" />
    <path d="M7 7.5h.01M7 16.5h.01M11 7.5h6M11 16.5h6" />
  </>
));

/** A circle half filled: light and dark. */
export const AppearanceIcon = icon(() => (
  <>
    <circle cx="12" cy="12" r="9" />
    <path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor" />
  </>
));

/** A power symbol: what happens when Windows starts. */
export const PowerIcon = icon(() => (
  <>
    <path d="M12 3v8" />
    <path d="M6.6 6.6a8 8 0 1 0 10.8 0" />
  </>
));

/** Updates: two arrows going round. */
export const UpdateIcon = icon(() => (
  <>
    <path d="M20 11a8 8 0 0 0-14.3-4.4M4 13a8 8 0 0 0 14.3 4.4" />
    <path d="M5 3v4h4M19 21v-4h-4" />
  </>
));

/** Three lines: collapse or expand the sidebar. */
export const MenuIcon = icon(() => <path d="M4 6h16M4 12h16M4 18h16" />);

/** What stands for each screen where its name has no room. */
export const SCREEN_ICONS: Record<Screen, typeof LiveIcon> = {
  now: LiveIcon,
  history: HistoryIcon,
  connections: ConnectionsIcon,
  limits: LimitsIcon,
  log: LogIcon,
  settings: SettingsIcon,
};
