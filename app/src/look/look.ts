// How Sluice looks: what the user picked, where it is kept, and what it comes down to on this PC.
// No Solid, DOM or Tauri imports, so Node can run the tests. The signal is in lookStore.ts.
import { PLATFORM } from "../platform.ts";
import { isHex } from "./colour.ts";
import { ownPalette } from "./own.ts";
import { colours, OWN_START, THEMES, themeOf, type Colours, type Mode, type Palette } from "./themes.ts";

export const PICTURES = ["river", "chart", "bars", "map", "table"] as const;
export type Picture = (typeof PICTURES)[number];

const MODES = ["windows", "light", "dark"] as const;
const SPACINGS = ["roomy", "compact"] as const;
const MOTIONS = ["windows", "full", "calm", "still"] as const;
const BANKS = ["names", "icons"] as const;
export type ModeChoice = (typeof MODES)[number];
export type Spacing = (typeof SPACINGS)[number];
export type MotionChoice = (typeof MOTIONS)[number];
/** Full, without the flow lines, or one step a second. */
export type Motion = Exclude<MotionChoice, "windows">;

export interface Look {
  /** A theme's key, or "own". */
  theme: string;
  own: { water: string; land: string };
  mode: ModeChoice;
  picture: Picture;
  /** A key of `FONTS`, or `pc:` and the name of a font on this PC. */
  font: string;
  /** Text size in percent. */
  size: number;
  spacing: Spacing;
  motion: MotionChoice;
  /** What stands beside the gates: names with their numbers, or a strip of icons that leaves the room to the picture. */
  bank: (typeof BANKS)[number];
}

export const LOOK_KEY = "sluice.look";
/** Where versions up to 0.15 kept "light" or "dark". */
export const OLD_THEME_KEY = "sluice.theme";

export const SIZE = { least: 90, most: 150, step: 5 };

export const DEFAULT_LOOK: Look = {
  theme: THEMES[0].key,
  own: OWN_START,
  mode: "windows",
  picture: "river",
  font: "sluice",
  size: 100,
  spacing: "roomy",
  motion: "windows",
  bank: "names",
};

interface Font {
  name: string;
  /** For controls, names and sentences. */
  text: string;
  /** For the headline and figures. */
  display: string;
  /** Size of the display face against the one the layout was drawn with, whose letters are small. */
  displayScale: number;
}

const SANS = '"Segoe UI", sans-serif';
const same = (name: string, family: string, displayScale: number): Font => ({ name, text: family, display: family, displayScale });

export const FONTS: Record<string, Font> = {
  sluice: { name: "Sluice", text: `"Geologica", ${SANS}`, display: `"Ysabeau Office", ${SANS}`, displayScale: 1 },
  windows: {
    name: PLATFORM.fontName,
    text: `${PLATFORM.font}, ${SANS}`,
    display: `"Segoe UI Variable Display", ${SANS}`,
    displayScale: 0.86,
  },
  legible: same("High legibility", `"Atkinson Hyperlegible Next", ${SANS}`, 0.88),
  mono: same("Monospace", '"Cascadia Mono", Consolas, monospace', 0.8),
};

const PC_FONT = "pc:";

/** The family name of a font on this PC, or null for a built-in choice. */
export function pcFont(font: string): string | null {
  return font.startsWith(PC_FONT) ? font.slice(PC_FONT.length) : null;
}

export function pcFontChoice(family: string): string {
  return PC_FONT + family;
}

/** The fonts to choose from on this PC. A chosen one that is gone stays among them, as it is what is set. */
export function fontNames(installed: string[], font: string): string[] {
  const chosen = pcFont(font);
  if (chosen === null || installed.includes(chosen)) return installed;
  return [...installed, chosen].sort((a, b) => a.localeCompare(b));
}

function isFont(v: unknown): v is string {
  if (typeof v !== "string") return false;
  const family = pcFont(v);
  if (family === null) return Object.hasOwn(FONTS, v);
  // It is put between quotes in a style, so nothing that could end the quotes gets in.
  return family.length > 0 && family.length <= 64 && !/["'\\;{}<>\p{Cc}]/u.test(family);
}

function fontOf(choice: string): Font {
  const family = pcFont(choice);
  return family === null ? FONTS[choice] : same(family, `"${family}", ${SANS}`, 0.88);
}

const oneOf = <T extends string>(all: readonly T[], v: unknown, other: T): T => (all.includes(v as T) ? (v as T) : other);

/** The colours of a look, in words. */
export function themeWords(look: Look): string {
  const theme = look.theme === "own" ? "Your own colours" : themeOf(look.theme).name;
  return `${theme}, ${look.mode === "windows" ? PLATFORM.lightDark : look.mode}`;
}

function sizeOf(v: unknown): number {
  if (typeof v !== "number" || !Number.isFinite(v)) return DEFAULT_LOOK.size;
  return Math.min(SIZE.most, Math.max(SIZE.least, Math.round(v / SIZE.step) * SIZE.step));
}

/** Reads a saved look. Each value that is missing or damaged falls back on its own. */
export function parseLook(raw: string | null, oldTheme: string | null): Look {
  let saved: Record<string, unknown> = {};
  let found = false;
  try {
    const v: unknown = JSON.parse(raw ?? "null");
    if (typeof v === "object" && v !== null && !Array.isArray(v)) {
      saved = v as Record<string, unknown>;
      found = true;
    }
  } catch {
    // Not JSON: everything falls back.
  }
  const d = DEFAULT_LOOK;
  const own = (typeof saved.own === "object" && saved.own !== null ? saved.own : {}) as Record<string, unknown>;
  return {
    theme: oneOf([...THEMES.map((t) => t.key), "own"], saved.theme, d.theme),
    own: { water: isHex(own.water) ? own.water : d.own.water, land: isHex(own.land) ? own.land : d.own.land },
    mode: oneOf(MODES, found ? saved.mode : oldTheme, d.mode),
    picture: oneOf(PICTURES, saved.picture, d.picture),
    font: isFont(saved.font) ? saved.font : d.font,
    size: sizeOf(saved.size),
    spacing: oneOf(SPACINGS, saved.spacing, d.spacing),
    motion: oneOf(MOTIONS, saved.motion, d.motion),
    bank: oneOf(BANKS, saved.bank, d.bank),
  };
}

/** The part of `Storage` this uses, so tests can pass a stand-in. */
export interface LookStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

/** The saved look. Missing or blocked storage counts as nothing saved. */
export function readLook(storage: LookStorage | undefined): Look {
  try {
    return parseLook(storage?.getItem(LOOK_KEY) ?? null, storage?.getItem(OLD_THEME_KEY) ?? null);
  } catch {
    return parseLook(null, null);
  }
}

/** Saves the look. Missing or blocked storage is ignored: the look then lasts until the window closes. */
export function saveLook(storage: LookStorage | undefined, look: Look): void {
  try {
    storage?.setItem(LOOK_KEY, JSON.stringify(look));
    storage?.removeItem(OLD_THEME_KEY);
  } catch {
    // Nothing to do.
  }
}

/** What this PC asks for. */
export interface Surroundings {
  dark: boolean;
  /** Animations are switched off in Windows. */
  lessMotion: boolean;
  /** A Windows contrast theme is on. */
  contrastTheme: boolean;
}

/** What a look comes down to: nothing left to choose. */
export interface Resolved {
  mode: Mode;
  palette: Colours;
  motion: Motion;
  fonts: Font;
  /** Text size as a factor. */
  scale: number;
  spacing: Spacing;
  picture: Picture;
}

const paletteOf = (look: Look, mode: Mode): Palette =>
  look.theme === "own" ? ownPalette(look.own.water, look.own.land, mode) : themeOf(look.theme)[mode];

export function resolve(look: Look, pc: Surroundings): Resolved {
  const mode: Mode = look.mode === "windows" || pc.contrastTheme ? (pc.dark ? "dark" : "light") : look.mode;
  const base = pc.contrastTheme ? themeOf("ink")[mode] : paletteOf(look, mode);
  return {
    mode,
    palette: colours(base),
    motion: look.motion === "windows" ? (pc.lessMotion ? "still" : "full") : look.motion,
    fonts: fontOf(look.font),
    scale: look.size / 100,
    spacing: look.spacing,
    picture: look.picture,
  };
}

/** What the title bar of the window wears, or null to leave it to Windows. */
export function titleTint(look: Look, pc: Surroundings): { water: string; ink: string; dark: boolean } | null {
  if (pc.contrastTheme) return null;
  const { mode, palette } = resolve(look, pc);
  return { water: palette.water, ink: palette.ink, dark: mode === "dark" };
}

/** What the tray needs while there is no page: its colours for either taskbar, and the size of the popup's text. */
export function trayLook(look: Look) {
  const flow = (mode: Mode) => {
    const { down, up } = paletteOf(look, mode);
    return { down, up };
  };
  return { light: flow("light"), dark: flow("dark"), size: look.size };
}

/** The look for the popup next to the clock. It is too small for a map or a table, and its few apps always have names. */
export function forPopup(look: Look): Look {
  return { ...look, picture: look.picture === "table" || look.picture === "map" ? "bars" : look.picture, bank: "names" };
}
