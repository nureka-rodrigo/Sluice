// How dark a country is for what moved to and from it. No Solid, DOM or Tauri imports, so Node can run the tests.
import { mix } from "../look/colour.ts";
import type { Palette } from "../look/themes.ts";

/** From the land towards the ink, so that no shade looks like download, upload or a limit. The first is for nothing at all. */
const STEPS = [0, 0.17, 0.35, 0.56, 0.8];

export const mapShades = (p: Pick<Palette, "land" | "ink">): string[] => STEPS.map((t) => mix(p.land, p.ink, t));
