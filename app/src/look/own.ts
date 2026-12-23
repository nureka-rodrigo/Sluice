// A theme from two colours the user picks. Only their hue and strength are taken: how light the
// grounds are, and every other colour, is worked out so that the result keeps the rules in themes.ts.
import { contrast, fromOklch, mix, oklch } from "./colour.ts";
import { THEMES, type Mode, type Palette } from "./themes.ts";

const between = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v));

/** The picked colour as a ground: its hue, with a lightness and strength that text can stand on. */
function ground(picked: string, light: number, strongest: number): string {
  const { l, c, h } = oklch(picked);
  // A pick from inside the allowed band is kept as it is. Others keep a little of how light they are.
  const lean = between(l - 0.6, -0.35, 0.35) / 0.35;
  return fromOklch(light + lean * 0.02, Math.min(c, strongest), h);
}

/** A colour with the hue of `like` that has at least this contrast on every ground. */
function clear(like: string, grounds: string[], least: number, mode: Mode): string {
  const { l, c, h } = oklch(like);
  const step = mode === "light" ? -0.01 : 0.01;
  let at = l;
  let hex = like;
  while (grounds.some((g) => contrast(hex, g) < least) && at > 0 && at < 1) {
    at += step;
    hex = fromOklch(at, c, h);
  }
  return hex;
}

export function ownPalette(water: string, land: string, mode: Mode): Palette {
  const light = mode === "light";
  const w = ground(water, light ? 0.945 : 0.245, light ? 0.045 : 0.055);
  const l = ground(land, light ? 0.905 : 0.285, light ? 0.06 : 0.045);
  const base = THEMES[0][mode];
  const both = [w, l];
  const ink = clear(fromOklch(light ? 0.25 : 0.95, light ? 0.035 : 0.012, oklch(w).h), both, 9, mode);
  return {
    water: w,
    land: l,
    ink,
    waterSoft: clear(mix(ink, w, 0.45), [w], 5, mode),
    landSoft: clear(mix(ink, l, 0.45), [l], 5, mode),
    waterLine: mix(w, ink, 0.16),
    landLine: mix(l, ink, 0.18),
    down: clear(base.down, both, 3.2, mode),
    up: clear(base.up, both, 3.2, mode),
    gate: clear(base.gate, both, 3.2, mode),
  };
}
