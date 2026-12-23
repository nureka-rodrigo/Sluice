// The themes: the only place in the front end that names a colour. CSS gets them as custom
// properties (dress.ts) and the canvas reads the same object, so the two cannot drift apart.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { contrast, distance, fromOklch, oklch, readableOn } from "./colour.ts";

export type Mode = "light" | "dark";

/** What a theme decides, for one mode. Everything else follows from it, see `colours`. */
export interface Palette {
  /** The ground of the picture. */
  water: string;
  /** The ground of the bank with the apps. */
  land: string;
  /** Text and the wall. */
  ink: string;
  /** Quieter text, one for each ground. */
  waterSoft: string;
  landSoft: string;
  /** Rules and outlines, one for each ground. */
  waterLine: string;
  landLine: string;
  /** Traffic coming in and going out. */
  down: string;
  up: string;
  /** Limits, and nothing else. */
  gate: string;
}

export interface Theme {
  key: string;
  name: string;
  light: Palette;
  dark: Palette;
}

/** A palette with the shades and text colours worked out from it. */
export interface Colours extends Palette {
  /** Three shades of `down`, so streams side by side can be told apart. The first is `down`. */
  downs: [string, string, string];
  /** Text on each shade. */
  onDowns: [string, string, string];
  onUp: string;
  onGate: string;
}

const palette = (
  water: string,
  land: string,
  ink: string,
  waterSoft: string,
  landSoft: string,
  waterLine: string,
  landLine: string,
  down: string,
  up: string,
  gate: string,
): Palette => ({ water, land, ink, waterSoft, landSoft, waterLine, landLine, down, up, gate });

export const THEMES: Theme[] = [
  {
    key: "estuary",
    name: "Estuary",
    light: palette("#E4F1F6", "#F5EACB", "#10242F", "#46606D", "#685D3C", "#B9D1DB", "#D9C99B", "#0B639C", "#C4650F", "#A0005B"),
    dark: palette("#0C2334", "#28251A", "#E8F0F3", "#9DB3BF", "#B5AB8C", "#21435A", "#474029", "#47A4E5", "#D5813A", "#D2679F"),
  },
  {
    key: "polder",
    name: "Polder",
    light: palette("#E2ECEF", "#D3E2AE", "#16271B", "#4A5F56", "#4B5D2E", "#BACBD0", "#B4C888", "#005F8C", "#B55A17", "#8734E0"),
    dark: palette("#10262B", "#20301A", "#E9F1E6", "#9FB5AE", "#A9BC8C", "#264850", "#3A5030", "#0E899F", "#BD7138", "#C175FC"),
  },
  {
    key: "dusk",
    name: "Dusk",
    light: palette("#F6E6E4", "#DCD0E6", "#2A1A38", "#68596F", "#5C4D6A", "#DFC6C6", "#BFAED0", "#5346A7", "#B45600", "#00563C"),
    dark: palette("#2A1B3D", "#3B2436", "#F6EAF2", "#BFA9C6", "#D0AFC4", "#4B3563", "#5E3F57", "#9A86E0", "#E38305", "#1CB698"),
  },
  {
    key: "blueprint",
    name: "Blueprint",
    light: palette("#F3F6FB", "#DCE6F6", "#15397F", "#4A66A0", "#4A66A0", "#C2D0E8", "#B3C6E6", "#2B50C7", "#C56B0F", "#AC2162"),
    dark: palette("#17407F", "#123468", "#F1F6FF", "#B3C9EA", "#B3C9EA", "#3361A6", "#2F5A9C", "#92B6D5", "#E89265", "#FDEC3E"),
  },
  {
    key: "glacier",
    name: "Glacier",
    light: palette("#E2F3F3", "#DCE1E7", "#10282E", "#51666B", "#4A5C62", "#BACDCE", "#B3BCC2", "#007590", "#B85207", "#720A6F"),
    dark: palette("#0B2A30", "#23292F", "#E6F2F2", "#93A7AA", "#9DA7AA", "#2A464C", "#454C51", "#45BCD6", "#D97E38", "#BA5DB3"),
  },
  {
    key: "peat",
    name: "Peat",
    light: palette("#EADFCB", "#CDD7AE", "#2B2116", "#625749", "#56503D", "#CDC1AC", "#ADB88C", "#004360", "#AC430E", "#7D329A"),
    dark: palette("#241C15", "#262C19", "#F0E9DC", "#A39B90", "#A6A493", "#433931", "#494D3B", "#6BB6D9", "#D97E38", "#A86FCF"),
  },
  {
    key: "lagoon",
    name: "Lagoon",
    light: palette("#D2F1EA", "#FBE4D4", "#08302E", "#446663", "#5A6059", "#A9D2CA", "#DCC4B2", "#006B88", "#C64913", "#690070"),
    dark: palette("#06332F", "#35241F", "#E9F6F2", "#93ABA6", "#A9A39D", "#24504A", "#564943", "#4ABBDB", "#E57F4F", "#BB66C1"),
  },
  {
    // The highest contrast, also used when a Windows contrast theme is on.
    key: "ink",
    name: "Ink",
    light: palette("#FFFFFF", "#EDEDED", "#000000", "#3C3C3C", "#3C3C3C", "#8C8C8C", "#7E7E7E", "#0048A0", "#A14206", "#80005C"),
    dark: palette("#000000", "#1D1D1D", "#FFFFFF", "#CFCFCF", "#CFCFCF", "#6E6E6E", "#808080", "#7CBDFF", "#F4993C", "#E57BBA"),
  },
];

/** The grounds that a theme of one's own begins with. */
export const OWN_START = { water: "#A9D3E0", land: "#E5D39A" };

/** The theme with this key. An unknown one gives the default. */
export function themeOf(key: string): Theme {
  return THEMES.find((t) => t.key === key) ?? THEMES[0];
}

/** What is wrong with a palette, in words. Empty when it keeps every rule of the design (5.1). */
export function faults(p: Palette): string[] {
  const out: string[] = [];
  const least = (what: string, got: number, want: number) => {
    if (got < want) out.push(`${what}: ${got.toFixed(2)}, needs ${want}`);
  };
  for (const ground of ["water", "land"] as const) {
    least(`ink on ${ground}`, contrast(p.ink, p[ground]), 7);
    least(`soft ink on ${ground}`, contrast(p[`${ground}Soft`], p[ground]), 4.5);
    for (const mark of ["down", "up", "gate"] as const) least(`${mark} on ${ground}`, contrast(p[mark], p[ground]), 3);
  }
  for (const [a, b] of [["down", "up"], ["down", "gate"], ["up", "gate"]] as const) {
    least(`${a} and ${b}`, distance(p[a], p[b], "normal"), 15);
    least(`${a} and ${b} with red blindness`, distance(p[a], p[b], "protan"), 8);
    least(`${a} and ${b} with green blindness`, distance(p[a], p[b], "deutan"), 8);
  }
  return out;
}

/** The shades beside `down`: one each way if both stay clear on the water, else both away from it. */
function shades(p: Palette): Colours["downs"] {
  const { l, c, h } = oklch(p.down);
  const away = oklch(p.water).l > l ? -1 : 1;
  const step = (by: number) => fromOklch(l + by * away, c, h);
  const nearer = step(-0.07);
  return contrast(nearer, p.water) >= 3 ? [p.down, nearer, step(0.07)] : [p.down, step(0.06), step(0.12)];
}

export function colours(p: Palette): Colours {
  const downs = shades(p);
  const text = [p.water, p.ink];
  const on = (ground: string) => readableOn(ground, text);
  return { ...p, downs, onDowns: [on(downs[0]), on(downs[1]), on(downs[2])], onUp: on(p.up), onGate: on(p.gate) };
}
