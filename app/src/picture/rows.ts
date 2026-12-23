// Where the rows of apps are. The canvas ends its streams at them and the page puts the gates and
// names there, so both take the places from here. Lengths are CSS pixels, from the stage's top.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import type { Spacing } from "../look/look.ts";

export interface Rows {
  /** The top of the first row. The line that counts the apps is above it. */
  first: number;
  height: number;
  /** How many fit. */
  room: number;
  /** Kept free under the last row for "and 5 more". */
  below: number;
  /** Height of an open gate. */
  open: number;
  /** How far a plate that is up still reaches out above its opening. */
  plate: number;
}

/** More streams than this cannot be told apart. */
export const MOST_LANES = 8;

const SIZES: Record<Spacing, { least: number; most: number; open: number; plate: number }> = {
  roomy: { least: 54, most: 80, open: 38, plate: 11 },
  compact: { least: 42, most: 54, open: 30, plate: 9 },
};
const FIRST = 36;
const BELOW = 34;

/**
 * The rows for a stage of this height. They do not depend on how many apps there are, so that an
 * app that comes or goes does not move the others.
 */
export function layRows(stage: number, scale: number, spacing: Spacing): Rows {
  const { least, most, open, plate } = SIZES[spacing];
  const free = stage - (FIRST + BELOW) * scale;
  const room = Math.min(MOST_LANES, Math.max(1, Math.floor(free / (least * scale))));
  const height = Math.min(most * scale, Math.max(least * scale, free / room));
  return { first: FIRST * scale, height, room, below: BELOW * scale, open: open * scale, plate: plate * scale };
}

/** The middle of a row, which is the middle of its gate. */
export function rowMiddle(rows: Rows, i: number): number {
  return rows.first + rows.height * (i + 0.5);
}
