// Which part of the map is on show. No Solid, DOM or Tauri imports, so Node can run the tests.

export interface View {
  /** 1 is all of the map. */
  k: number;
  /** Where the top left of it is, in pixels. */
  x: number;
  y: number;
}

interface Size {
  width: number;
  height: number;
}

/** All of the map. */
export const HOME: View = { k: 1, x: 0, y: 0 };
export const MOST_ZOOM = 16;

/** The same view, with no way past the edges. */
export function kept(v: View, size: Size): View {
  const within = (at: number, length: number) => Math.min(0, Math.max(length - length * v.k, at));
  return { k: v.k, x: within(v.x, size.width), y: within(v.y, size.height) };
}

/** Nearer or further away by the factor `by`, with what is at `at` staying there. */
export function zoomed(v: View, by: number, at: { x: number; y: number }, size: Size): View {
  const k = Math.min(MOST_ZOOM, Math.max(1, v.k * by));
  const f = k / v.k;
  return kept({ k, x: at.x - (at.x - v.x) * f, y: at.y - (at.y - v.y) * f }, size);
}
