// Puts a look on the page: every colour, font and size as custom properties for the stylesheets.
// The canvas does not read these. It gets the same palette object, so nothing has to be parsed back.
import type { Resolved } from "./look.ts";

/** Size of normal text at 100%, which every other size is a multiple of. */
export const BASE_PX = 14;

/** The style of the root element for this look. */
export function dress(look: Resolved): Record<string, string> {
  const c = look.palette;
  return {
    "--water": c.water,
    "--land": c.land,
    "--ink": c.ink,
    "--water-soft": c.waterSoft,
    "--land-soft": c.landSoft,
    "--water-line": c.waterLine,
    "--land-line": c.landLine,
    "--down": c.down,
    "--up": c.up,
    "--gate": c.gate,
    "--on-down": c.onDowns[0],
    "--on-up": c.onUp,
    "--on-gate": c.onGate,
    "--text-font": look.fonts.text,
    "--display-font": look.fonts.display,
    "--display-scale": String(look.fonts.displayScale),
    "font-size": `${BASE_PX * look.scale}px`,
  };
}

/** Applies it, with what a stylesheet can ask for as attributes. */
export function wear(look: Resolved, root: HTMLElement = document.documentElement): void {
  for (const [name, value] of Object.entries(dress(look))) root.style.setProperty(name, value);
  root.dataset.mode = look.mode;
  root.dataset.spacing = look.spacing;
  root.dataset.motion = look.motion;
}
