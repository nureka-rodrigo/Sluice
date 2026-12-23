// Where Find can take you: to the page of an app, a screen or a setting. No Solid, DOM or Tauri
// imports, so Node can run the tests.
import { filterApps } from "./filter.ts";
import { SCREENS, type Screen } from "./screens.ts";
import { BESIDE, findSettings, SETTINGS } from "./settingList.ts";
import { rank } from "./wordMatch.ts";

export interface Jump {
  kind: "screen" | "app" | "setting";
  /** The screen, the app's path or the setting. */
  key: string;
  label: string;
  /** What it is, or where. */
  under: string;
}

export const MOST_JUMPS = 7;
const MOST_APPS = 5;
/** One letter is the beginning of nearly everything. */
const LEAST_LETTERS = 2;
/** From here on the other words for a thing count too. With fewer letters they are mostly noise. */
const LETTERS_FOR_MORE = 3;

const placeName = (where: Screen | "look") => (where === "look" ? "Look" : SCREENS.find((s) => s.screen === where)!.label);

/** What `query` can mean from the screen `here`, the likeliest first. */
export function jumps(query: string, apps: { app: string; name: string }[], here: Screen): Jump[] {
  const typed = query.trim();
  if (typed.length < LEAST_LETTERS) return [];
  const all: { jump: Jump; at: number }[] = [];
  const more = (words: string) => (typed.length < LETTERS_FOR_MORE ? "" : words);
  for (const { screen, label, words } of SCREENS) {
    const at = rank(typed, label, more(words));
    if (screen !== here && at !== null) all.push({ jump: { kind: "screen", key: screen, label, under: "Screen" }, at });
  }
  const found = filterApps(apps, typed)
    // Part of a word or of the path will do for an app, as its name is not ours to know.
    .map((a) => ({ jump: { kind: "app" as const, key: a.app, label: a.name, under: "App" }, at: rank(typed, a.name) ?? 3 }))
    .sort((a, b) => a.at - b.at);
  all.push(...found.slice(0, MOST_APPS));
  for (const id of findSettings(typed)) {
    const { label, words, where } = SETTINGS[id];
    // Those of Settings itself are narrowed on the screen.
    if (here === "settings" && where === here && !BESIDE.includes(id)) continue;
    const at = rank(typed, label, more(words));
    if (at !== null) all.push({ jump: { kind: "setting", key: id, label, under: placeName(where) }, at });
  }
  return all
    .sort((a, b) => a.at - b.at)
    .slice(0, MOST_JUMPS)
    .map((j) => j.jump);
}
