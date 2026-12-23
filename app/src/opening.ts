// Where the plate of the large gate is in its opening. Uploads flow through the upper part and
// downloads below them, so that a cap reaches only the uploads and a block goes through both.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { depthOf, SHUT } from "./gateRules.ts";
import { MIN_CAP } from "./limits.ts";

/** The share of the opening that is the uploads'. */
export const UPLOADS = 0.76;
const LOWEST = depthOf(MIN_CAP);

/** The lower edge of a plate at this depth, from 0 at the top of the opening to 1 at its sill. */
export function placeOf(depth: number): number {
  return depth <= LOWEST ? (depth / LOWEST) * UPLOADS : UPLOADS + ((depth - LOWEST) / (SHUT - LOWEST)) * (1 - UPLOADS);
}

/** The depth of a plate whose lower edge is there. */
export function depthAt(place: number): number {
  const p = Math.min(1, Math.max(0, place));
  return p <= UPLOADS ? (p / UPLOADS) * LOWEST : LOWEST + ((p - UPLOADS) / (1 - UPLOADS)) * (SHUT - LOWEST);
}
