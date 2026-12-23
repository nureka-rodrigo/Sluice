// How a picture shares out its width. No Solid, DOM or Tauri imports, so Node can run the tests.

/** Room for the streams to turn to their gates, in a picture that ends at `wall`. CSS pixels. */
export function fanWidth(wall: number): number {
  const least = Math.min(110, wall * 0.42);
  return Math.min(215, Math.max(least, wall * 0.2));
}

/** How many columns a picture of this width is drawn in, so that a bend shows no corners. */
export function columnsIn(width: number): number {
  return Math.round(Math.min(720, Math.max(150, width / 2.4)));
}

/** Of labels this wide and this far apart, every how many there is room for. */
export function everyNth(wide: number, apart: number): number {
  return apart > 0 ? Math.max(1, Math.ceil(wide / apart)) : 1;
}

/** Where the chart begins and ends, with the numbers of its axis before it. `scale` is the size of the text. */
export function chartSides(wall: number, scale: number): { from: number; to: number } {
  return { from: (wall < 260 * scale ? 70 : 78) * scale, to: wall - Math.min(46, wall * 0.1) };
}
