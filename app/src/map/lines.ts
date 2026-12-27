// The lines from one country to the others. No Solid, DOM or Tauri imports, so Node can run the tests.

interface Point {
  x: number;
  y: number;
}

/** How high a line rises, against how far it goes. */
const BEND = 0.18;
const THIN = 1;
const THICK = 8;
/** Pixels for each ten times as fast. */
const STEP = 1.4;
/** Bytes a second that still make the thinnest line. */
const SLOW = 1_000;

const round = (n: number) => Math.round(n * 10) / 10;

/** How thick a line is for so many bytes a second. Nothing moves, no line. */
export function thickness(bps: number): number {
  if (bps <= 0) return 0;
  return Math.min(THICK, Math.max(THIN, THIN + STEP * Math.log10(bps / SLOW)));
}

/** A line as an SVG path that rises to the north on its way. `aside` moves it over, so that two can lie next to each other. */
export function lineTo(from: Point, to: Point, aside: number): string {
  const [dx, dy] = [to.x - from.x, to.y - from.y];
  const far = Math.hypot(dx, dy);
  if (far < 1) return "";
  const [ax, ay] = [(-dy / far) * aside, (dx / far) * aside];
  const at = (x: number, y: number) => `${round(x + ax)} ${round(y + ay)}`;
  return `M${at(from.x, from.y)}Q${at((from.x + to.x) / 2, (from.y + to.y) / 2 - far * BEND)} ${at(to.x, to.y)}`;
}
