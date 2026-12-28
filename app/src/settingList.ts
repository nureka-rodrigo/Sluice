// Every setting, by the words people look for it with. The Settings screen and Find both read it.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import type { Screen } from "./screens.ts";
import { rank } from "./wordMatch.ts";

interface Setting {
  label: string;
  /** Other words for it. */
  words: string;
  /** The part of its place that it is in. */
  part: string;
  /** The screen it is on, or the panel for how Sluice looks. */
  where: Screen | "look";
}

export const SETTINGS = {
  tray: { label: "Keep running when the window is closed", words: "tray clock background quit exit minimize", part: "Window", where: "settings" },
  autostart: { label: "Open Sluice when I sign in", words: "start startup boot login autostart automatically", part: "Window", where: "settings" },
  notifications: { label: "Notifications", words: "alerts warnings", part: "Notifications", where: "settings" },
  new_app: { label: "New app online", words: "first time", part: "Notifications", where: "settings" },
  upload: { label: "Unusual upload", words: "sends much data", part: "Notifications", where: "settings" },
  system: { label: "Network settings changed", words: "dns proxy hosts file", part: "Notifications", where: "settings" },
  device: { label: "New device on your network", words: "local phone own private home", part: "Notifications", where: "settings" },
  weekly: { label: "Weekly summary", words: "report", part: "Notifications", where: "settings" },
  plan: { label: "Data plan", words: "allowance quota monthly limit cap gb metered", part: "Data plan", where: "settings" },
  wifi: { label: "Look-alike Wi-Fi", words: "wifi wireless evil twin location", part: "Wi-Fi safety", where: "settings" },
  countries: { label: "Countries", words: "flags geo ip location map world download", part: "Lists", where: "settings" },
  hosts: { label: "Ad and malware hosts", words: "trackers block list download", part: "Lists", where: "settings" },
  kept: { label: "Your history", words: "kept keeps retention days folder storage delete privacy", part: "Your history", where: "settings" },
  update: { label: "Updates", words: "version new release check", part: "Updates", where: "settings" },
  service: { label: "The service", words: "start stop repair uninstall remove set up install administrator", part: "The service", where: "settings" },
  support: { label: "Support Sluice", words: "donate coffee free open source about", part: "Support Sluice", where: "settings" },
  look: { label: "Look", words: "appearance", part: "Look", where: "look" },
  theme: { label: "Theme", words: "dark light mode night colours colors contrast", part: "Look", where: "look" },
  picture: { label: "Picture", words: "river chart bars map world table graph", part: "Look", where: "look" },
  font: { label: "Font", words: "typeface letters legible installed", part: "Look", where: "look" },
  size: { label: "Text size", words: "zoom scale bigger larger smaller", part: "Look", where: "look" },
  spacing: { label: "Spacing", words: "compact roomy dense", part: "Look", where: "look" },
  motion: { label: "Motion", words: "animation still calm", part: "Look", where: "look" },
  speeds: { label: "Speed units", words: "bits bytes mbps", part: "Look", where: "look" },
  block_new: { label: "Block new programs", words: "unknown apps allow", part: "Limits", where: "limits" },
  profiles: { label: "Profiles", words: "sets of limits switch home", part: "Limits", where: "limits" },
  prompt: { label: "Ask before limits change", words: "admin approval administrator uac", part: "Limits", where: "limits" },
  ping: { label: "Connection quality", words: "ping latency delay router internet lost", part: "Connections", where: "connections" },
} as const satisfies Record<string, Setting>;

export type SettingId = keyof typeof SETTINGS;
export type SettingPart = (typeof SETTINGS)[SettingId]["part"];
const ALL = Object.keys(SETTINGS) as SettingId[];

/** These are on the bank of Settings, where they stay whatever is looked for. */
export const BESIDE: readonly SettingId[] = ["service", "support"];

/** Whether a setting stays on show while `query` is looked for. */
export function matchesSetting(id: SettingId, query: string): boolean {
  const { label, words, part } = SETTINGS[id];
  return rank(query, label, `${part} ${words}`) !== null;
}

/** The settings in a part of a screen. */
export const inPart = (part: SettingPart) => ALL.filter((id) => SETTINGS[id].part === part);

/** The settings that `query` can mean, the likeliest first. A part is not found by all that is in it. */
export function findSettings(query: string): SettingId[] {
  if (query.trim() === "") return [];
  return ALL.map((id) => ({ id, at: rank(query, SETTINGS[id].label, SETTINGS[id].words) }))
    .filter((s) => s.at !== null)
    .sort((a, b) => a.at! - b.at!)
    .map((s) => s.id);
}
