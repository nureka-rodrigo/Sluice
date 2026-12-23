// The current look as Solid signals, and the browser wiring around it. Kept apart from look.ts so
// that the rules stay testable under Node.
import { createSignal } from "solid-js";
import { wear } from "./dress.ts";
import { DEFAULT_LOOK, LOOK_KEY, readLook, resolve, saveLook, type Look, type Surroundings } from "./look.ts";

const ASKS = {
  dark: "(prefers-color-scheme: dark)",
  lessMotion: "(prefers-reduced-motion: reduce)",
  contrastTheme: "(forced-colors: active)",
} satisfies Record<keyof Surroundings, string>;

const calm: Surroundings = { dark: false, lessMotion: false, contrastTheme: false };

const [look, setLook] = createSignal<Look>(DEFAULT_LOOK);
const [shown, setShown] = createSignal(resolve(DEFAULT_LOOK, calm));

/** What the user picked. */
export { look };
/** What it comes down to on this PC. */
export { shown };

function storage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

function surroundings(): Surroundings {
  const is = (query: string) => window.matchMedia(query).matches;
  return { dark: is(ASKS.dark), lessMotion: is(ASKS.lessMotion), contrastTheme: is(ASKS.contrastTheme) };
}

function show(next: Look): void {
  const resolved = resolve(next, surroundings());
  // The page first: what follows the signal may measure text.
  wear(resolved);
  setLook(next);
  setShown(resolved);
}

/** Applies the saved look and keeps up with Windows and with other windows. Call once, before `render`. */
export function initLook(): void {
  show(readLook(storage()));
  for (const query of Object.values(ASKS)) window.matchMedia(query).addEventListener("change", () => show(look()));
  // The tray's popup is a window of its own with the same storage.
  window.addEventListener("storage", (e) => {
    if (e.key === LOOK_KEY) show(readLook(storage()));
  });
}

/** Changes part of the look, for now and for the next start. */
export function changeLook(change: Partial<Look>): void {
  const next = { ...look(), ...change };
  saveLook(storage(), next);
  show(next);
}
