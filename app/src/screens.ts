// The screens, by name and by what people look for on them. No Solid, DOM or Tauri imports, so Node can run the tests.

import type { List } from "./historyRows.ts";

export type Screen = "now" | "history" | "connections" | "limits" | "log" | "settings";

export const SCREENS: { screen: Screen; label: string; words: string }[] = [
  { screen: "now", label: "Now", words: "live river traffic speed" },
  { screen: "history", label: "History", words: "past usage used data today week month hosts countries map" },
  { screen: "connections", label: "Connections", words: "hosts addresses ports open servers" },
  { screen: "limits", label: "Limits", words: "blocked blocks capped caps gates schedule" },
  { screen: "log", label: "Log", words: "alerts warnings noticed" },
  { screen: "settings", label: "Settings", words: "options preferences" },
];

/** Whether being cut off has to be said above it. The others have it on their bank, with the way back. */
export const saysCutOff = (screen: Screen) => screen !== "now" && screen !== "limits";

/** Whether all that is on its bank has an icon to go by. The names of hosts, countries and types have none. */
export const hasSigns = (screen: Screen, list: List) => screen !== "history" || list === "apps";
