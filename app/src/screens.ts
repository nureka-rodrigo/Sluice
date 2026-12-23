// The screens, by name and by what people look for on them. No Solid, DOM or Tauri imports, so Node can run the tests.

export type Screen = "now" | "history" | "connections" | "limits" | "log" | "settings";

export const SCREENS: { screen: Screen; label: string; words: string }[] = [
  { screen: "now", label: "Now", words: "live river traffic speed" },
  { screen: "history", label: "History", words: "past usage used data today week month hosts" },
  { screen: "connections", label: "Connections", words: "hosts addresses ports open servers" },
  { screen: "limits", label: "Limits", words: "blocked blocks capped caps gates schedule" },
  { screen: "log", label: "Log", words: "alerts warnings noticed" },
  { screen: "settings", label: "Settings", words: "options preferences" },
];
