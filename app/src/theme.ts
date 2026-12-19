// Theme helpers: pure rules plus thin DOM and storage functions. No Solid or
// Tauri imports, so Node's type stripping can run the tests; the reactive
// signal lives in themeStore.ts.

export type Theme = "light" | "dark";

/** What the user picked: a fixed theme, or to follow Windows. */
export type ThemePreference = "system" | "light" | "dark";

export const THEME_KEY = "sluice.theme";

/** The part of `Storage` the theme uses, so tests can pass a stand-in. */
export interface ThemeStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem?(key: string): void;
}

/** A saved value is trusted only if it is exactly "light" or "dark". */
export function parseSaved(v: string | null): Theme | null {
  return v === "light" || v === "dark" ? v : null;
}

/** The saved choice wins; with none, follow the system. */
export function resolveTheme(saved: Theme | null, systemDark: boolean): Theme {
  return saved ?? (systemDark ? "dark" : "light");
}

/** Nothing saved means the theme follows Windows. */
export function preferenceOf(saved: Theme | null): ThemePreference {
  return saved ?? "system";
}

export function toggleTheme(t: Theme): Theme {
  return t === "dark" ? "light" : "dark";
}

/** Reads the saved choice. Missing or blocked storage counts as nothing saved. */
export function readSaved(storage: ThemeStorage | undefined): Theme | null {
  try {
    return parseSaved(storage?.getItem(THEME_KEY) ?? null);
  } catch {
    return null;
  }
}

/** Saves the choice. Missing or blocked storage is ignored. */
export function saveTheme(storage: ThemeStorage | undefined, t: Theme): void {
  try {
    storage?.setItem(THEME_KEY, t);
  } catch {
    // Nothing to do: the choice just won't survive a restart.
  }
}

/** Forgets the saved choice, so the theme follows Windows. Missing or blocked storage is ignored. */
export function clearSaved(storage: ThemeStorage | undefined): void {
  try {
    storage?.removeItem?.(THEME_KEY);
  } catch {
    // Nothing to do: the old choice just stays saved.
  }
}

/** Switches the stylesheet's token set (`:root[data-theme="light"]`). */
export function applyTheme(t: Theme): void {
  document.documentElement.dataset.theme = t;
}
