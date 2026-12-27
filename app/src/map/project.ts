// Where a place is on the map, and which part of the map is on show. No Solid, DOM or Tauri imports,
// so Node can run the tests, and the script that makes the outlines can use it.

/** Units across the whole world. The outlines are whole numbers of them. */
const ACROSS = 8000;
/** The map ends here, as nearly nobody has traffic with Antarctica. */
const NORTH = 83.7;
const SOUTH = -59;

// Equal Earth, by Šavrič, Patterson and Jenny. Areas keep their size against each other.
const [A1, A2, A3, A4] = [1.340264, -0.081106, 0.000893, 0.003796];
const M = Math.sqrt(3) / 2;
const rad = (degrees: number) => (degrees * Math.PI) / 180;
const UNIT = ACROSS / ((2 * Math.PI) / (M * A1));

function plain(lon: number, lat: number): [number, number] {
  const t = Math.asin(M * Math.sin(rad(lat)));
  const t2 = t * t;
  const t6 = t2 * t2 * t2;
  return [
    (rad(lon) * Math.cos(t)) / (M * (A1 + 3 * A2 * t2 + t6 * (7 * A3 + 9 * A4 * t2))),
    t * (A1 + A2 * t2 + t6 * (A3 + A4 * t2)),
  ];
}

const TOP = plain(0, NORTH)[1];

/** The size of the map in its own units. */
export const MAP = { width: ACROSS, height: Math.round((TOP - plain(0, SOUTH)[1]) * UNIT) };

/** A place in map units, from the top left. */
export function equalEarth(lon: number, lat: number): [number, number] {
  const [x, y] = plain(lon, lat);
  return [ACROSS / 2 + x * UNIT, (TOP - y) * UNIT];
}
