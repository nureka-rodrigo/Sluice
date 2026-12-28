// What is called or done differently on each system. The one place that asks which one this is.
// No Solid or Tauri imports, so Node's type stripping can run the tests.

export interface Platform {
  /** The package sets the service up and removes it, not the app. */
  packaged: boolean;
  /** The system, or what shows its notifications, within a sentence and at the start of one. */
  desktop: string;
  Desktop: string;
  systemApp: string;
  itself: string;
  proxyChanged: string;
  noDaemon: string;
  notInstalled: string;
  older: string;
  /** While the prompt for the password or for approval is up. */
  waiting: string;
  /** How to run `sluiced` by hand after a button failed. */
  byHand(command: string): string;
  dataFolder: string;
  dataReaders: string;
  restart: string;
  notNew: string;
  blockHint: string;
  /** How long limits last without the service. */
  stoppedNote: string;
  prompt: string;
  match: string;
  lightDark: string;
  still: string;
  fontName: string;
  font: string;
  privateNetwork: string;
  /** The user says which network is their own, as the system does not know. */
  asksOwnNetwork: boolean;
  /** Who a program is from, for `by` of a `Publisher`. */
  madeBy(by: string): string;
  wifiAccess: string;
  wifiJoin: string;
  /** Said when the desktop has no place for the icon. */
  noTray: string;
}

export const WINDOWS: Platform = {
  packaged: false,
  desktop: "Windows",
  Desktop: "Windows",
  systemApp: "Windows system",
  itself: "This is Windows itself, so Sluice does not limit it.",
  proxyChanged: "A user's proxy settings changed. Check them in Windows Settings.",
  noDaemon: "Sluice cannot find sluiced.exe.",
  notInstalled:
    "Sluice counts what each app sends and receives with a small service in the background. Windows asks for administrator rights once, to install it.",
  older: "The service is older than this version of Sluice. Update it to see your traffic.",
  waiting: "Waiting for Windows.",
  byHand: (command) => `Run sluiced ${command} from an administrator terminal to see why.`,
  dataFolder: "%ProgramData%\\Sluice",
  dataReaders: "only administrators",
  restart: "a restart of Windows",
  notNew: "come with Windows or sit on a network share",
  blockHint: "Cuts this program off. Windows still does name lookups and background downloads for it.",
  stoppedNote: "Blocked and capped apps stay limited while the service is stopped.",
  prompt: "Windows asks before any block or cap is added or removed.",
  match: "Match Windows",
  lightDark: "light or dark as in Windows",
  still: "Full, or still when animations are off in Windows.",
  fontName: "Windows",
  font: '"Segoe UI Variable Text"',
  privateNetwork: "On a network that Windows marks as private, once Sluice has learnt what is on it.",
  asksOwnNetwork: false,
  madeBy: (by) => `Signed by ${by}`,
  wifiAccess: " Windows only lets an app read the Wi-Fi with location access for desktop apps.",
  wifiJoin: "Not on Wi-Fi now. Windows may ask for location access when you join.",
  noTray: "",
};

export const LINUX: Platform = {
  packaged: true,
  desktop: "your desktop",
  Desktop: "Your desktop",
  systemApp: "Linux system",
  itself: "This is Linux itself, so Sluice does not limit it.",
  proxyChanged: "A user's proxy settings changed. Check them in your system settings.",
  noDaemon: "Sluice cannot find its service, sluiced. Install the Sluice package again.",
  notInstalled: "The service that counts your traffic is not installed. Install the Sluice package again.",
  older: "The service is older than this version of Sluice. Restart this PC to see your traffic.",
  waiting: "Waiting for your password.",
  byHand: (command) => `Run sudo sluiced ${command} in a terminal to see why.`,
  dataFolder: "/var/lib/sluice",
  dataReaders: "only the administrator",
  restart: "a restart of this PC",
  notNew: "come with your system",
  blockHint: "Cuts this program off. The system still does name lookups for it.",
  stoppedNote: "Blocked and capped apps stay limited while the service is stopped, until this PC restarts.",
  prompt: "You are asked for a password before any block or cap is added or removed.",
  match: "Match the system",
  lightDark: "light or dark as in your system",
  still: "Full, or still when animations are off in your system.",
  fontName: "System",
  font: "system-ui",
  privateNetwork: "On a network that you mark as your own, once Sluice has learnt what is on it.",
  asksOwnNetwork: true,
  madeBy: (by) => `From ${by}`,
  wifiAccess: "",
  wifiJoin: "Not on Wi-Fi now.",
  noTray: "This desktop has no place for the icon, so closing the window quits Sluice. On GNOME, the AppIndicator extension adds one.",
};

export const platformOf = (userAgent: string): Platform => (/\bLinux\b/.test(userAgent) ? LINUX : WINDOWS);

export const PLATFORM = platformOf(globalThis.navigator?.userAgent ?? "");
