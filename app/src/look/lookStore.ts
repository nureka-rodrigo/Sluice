// The current look as Solid signals, and the browser wiring around it. Kept apart from look.ts so
// that the rules stay testable under Node.
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { wear } from "./dress.ts";
import { DEFAULT_LOOK, forPopup, LOOK_KEY, readLook, resolve, saveLook, titleTint, trayLook, type Look, type Surroundings } from "./look.ts";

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

/** This page is the popup next to the clock. */
let popup = false;

const saved = () => (popup ? forPopup(readLook(storage())) : readLook(storage()));

/** What the tray was told last, and when it hears the next. */
let told = "";
let telling: ReturnType<typeof setTimeout> | undefined;
/** A colour that is being picked changes many times a second, and the tray keeps what it hears in a file. */
const SETTLED_MS = 300;

/** The title bar and the tray wear the same colours. */
function dressPc(look: Look, pc: Surroundings): void {
  // Each time, as Windows sets the title bar back when it goes from light to dark itself.
  void invoke("window_tint", { tint: titleTint(look, pc) }).catch(() => {});
  clearTimeout(telling);
  telling = setTimeout(() => {
    const tray = trayLook(look);
    if (JSON.stringify(tray) === told) return;
    told = JSON.stringify(tray);
    void invoke("prefs_set_tray_look", { look: tray }).catch(() => {});
  }, SETTLED_MS);
}

function show(next: Look): void {
  const pc = surroundings();
  const resolved = resolve(next, pc);
  // The page first: what follows the signal may measure text.
  wear(resolved);
  setLook(next);
  setShown(resolved);
  if (!popup) dressPc(next, pc);
}

/** Applies the saved look and keeps up with Windows and with other windows. Call once, before `render`. */
export function initLook(inPopup: boolean): void {
  popup = inPopup;
  show(saved());
  for (const query of Object.values(ASKS)) window.matchMedia(query).addEventListener("change", () => show(look()));
  // The tray's popup is a window of its own with the same storage.
  window.addEventListener("storage", (e) => {
    if (e.key === LOOK_KEY) show(saved());
  });
}

/** Changes part of the look, for now and for the next start. */
export function changeLook(change: Partial<Look>): void {
  const next = { ...look(), ...change };
  saveLook(storage(), next);
  show(next);
}
