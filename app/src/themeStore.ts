// The current theme as a Solid signal, and the browser wiring around it.
// Kept apart from theme.ts so the pure helpers stay testable under Node.
import { createSignal } from "solid-js";
import {
  applyTheme,
  clearSaved,
  preferenceOf,
  readSaved,
  resolveTheme,
  saveTheme,
  toggleTheme,
  type Theme,
  type ThemePreference,
} from "./theme.ts";

const DARK_QUERY = "(prefers-color-scheme: dark)";

export const [theme, setTheme] = createSignal<Theme>("dark");

/** What the user picked in Settings (or by pressing the toggle): Follow Windows, Light or Dark. */
export const [preference, setPreference] = createSignal<ThemePreference>("system");

// True once the user has pressed the toggle, even if storage refused the save.
let pressed = false;

function storage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

function show(t: Theme) {
  // Set the attribute first: effects that follow the signal (the chart) read computed colours.
  applyTheme(t);
  setTheme(t);
}

/**
 * Applies the starting theme (the saved choice, else Windows') and, while
 * nothing is saved, keeps following Windows. Call once, before `render`.
 */
export function initTheme(): void {
  const media = window.matchMedia(DARK_QUERY);
  const saved = readSaved(storage());
  setPreference(preferenceOf(saved));
  show(resolveTheme(saved, media.matches));
  media.addEventListener("change", () => {
    const saved = readSaved(storage());
    if (!pressed && saved === null) show(resolveTheme(null, media.matches));
  });
}

/** The toggle button: apply the opposite theme and save it from now on. */
export function flipTheme(): void {
  pressed = true;
  const next = toggleTheme(theme());
  show(next);
  saveTheme(storage(), next);
  setPreference(next);
}

/**
 * Settings: Follow Windows forgets the saved choice and takes Windows' theme
 * now, and from then on whenever Windows changes. Light and Dark save the
 * choice and apply it.
 */
export function choosePreference(p: ThemePreference): void {
  setPreference(p);
  if (p === "system") {
    pressed = false;
    clearSaved(storage());
    show(resolveTheme(null, window.matchMedia(DARK_QUERY).matches));
  } else {
    pressed = true;
    saveTheme(storage(), p);
    show(p);
  }
}
