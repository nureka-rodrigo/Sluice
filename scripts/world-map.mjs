// Makes app/src/map/world.json, the outlines of the world map, from Natural Earth's countries at 1:50m
// (public domain). Fetch ne_50m_admin_0_countries.geojson and ne_50m_admin_0_tiny_countries.geojson
// from https://github.com/nvkelso/natural-earth-vector, then:
//
//   node scripts/world-map.mjs <countries.geojson> <tiny_countries.geojson>
import { readFileSync, writeFileSync } from "node:fs";
import { equalEarth, MAP } from "../app/src/map/project.ts";

const OUT = new URL("../app/src/map/world.json", import.meta.url);
/** How far an outline may be from the real one, in map units. */
const OFF = 0.9;
/** Islands smaller than this many square units are left out, unless they are all of a country. */
const SPECK = 12;

/** Parts of a country far away from it that addresses have a code of their own for: the country, the code, west, south, east, north. */
const PARTS = [
  ["FR", "GF", -55, 1, -51, 6.5], ["FR", "GP", -62, 15.8, -61, 16.6], ["FR", "MQ", -61.3, 14.3, -60.7, 15],
  ["FR", "RE", 55, -21.5, 56, -20.7], ["FR", "YT", 44.9, -13.1, 45.4, -12.5], ["NL", "BQ", -69, 11.9, -62.8, 17.8],
  ["NO", "SJ", 10, 74, 35, 81], ["NO", "SJ", -9.5, 70.5, -7, 71.5], ["NO", "BV", 3, -55, 4, -54], ["NZ", "TK", -173, -9.6, -171, -8.3],
  ["AU", "CX", 105, -11, 106, -10], ["AU", "CC", 96.5, -12.5, 97.2, -11.5],
];
/** Places with traffic of their own and no outline at this scale. Antarctica is off the map, so it stands at its edge. */
const POINTS = [["UM", 166.6, 19.3], ["BV", 3.4, -54.4], ["AQ", -58, -58.4]];

const read = (path) => JSON.parse(readFileSync(path, "utf8")).features;
const [countries, tiny] = process.argv.slice(2).map(read);
if (!countries || !tiny) throw new Error("Give the two files of Natural Earth.");

const codeOf = (f) => (/^[A-Z]{2}$/.test(f.properties.ISO_A2_EH) ? f.properties.ISO_A2_EH : null);

/** Every piece of land as rings of whole map units, with the code it goes by. */
const pieces = [];
const labels = new Map();
for (const f of countries) {
  const code = codeOf(f);
  if (code === "AQ") continue;
  const all = f.geometry.type === "Polygon" ? [f.geometry.coordinates] : f.geometry.coordinates;
  for (const rings of all) {
    const [lon, lat] = rings[0][0];
    const part = PARTS.find(([of, , w, s, e, n]) => of === code && lon >= w && lon <= e && lat >= s && lat <= n)?.[1];
    pieces.push({ code: part ?? code, rings: rings.map(onGrid).filter((r) => r.length > 2) });
  }
  if (code && !labels.has(code)) labels.set(code, equalEarth(f.properties.LABEL_X, f.properties.LABEL_Y));
}

/** A ring in whole units, without its repeated end and without points that fell together. */
function onGrid(ring) {
  const out = [];
  for (const [lon, lat] of ring) {
    const p = equalEarth(lon, lat).map(Math.round).join();
    if (p !== out.at(-1)) out.push(p);
  }
  while (out.length > 1 && out[0] === out.at(-1)) out.pop();
  return out;
}

// A border belongs to two countries, and has to come out the same for both. So outlines are cut where
// borders meet, and each stretch between is made simpler once.
const beside = new Map();
const meets = new Set();
for (const { rings } of pieces) {
  for (const ring of rings) {
    ring.forEach((p, i) => {
      const pair = [ring.at(i - 1), ring[(i + 1) % ring.length]].sort().join(" ");
      const was = beside.get(p);
      if (was === undefined) beside.set(p, pair);
      else if (was !== pair) meets.add(p);
    });
  }
}

const xy = (p) => p.split(",").map(Number);
const simple = new Map();

function away(p, a, b) {
  const [[x, y], [ax, ay], [bx, by]] = [xy(p), xy(a), xy(b)];
  const [dx, dy] = [bx - ax, by - ay];
  const long = dx * dx + dy * dy;
  const t = long === 0 ? 0 : Math.min(1, Math.max(0, ((x - ax) * dx + (y - ay) * dy) / long));
  return Math.hypot(x - ax - t * dx, y - ay - t * dy);
}

/** Douglas-Peucker. */
function simplify(line) {
  let far = 0;
  let at = 0;
  for (let i = 1; i < line.length - 1; i++) {
    const d = away(line[i], line[0], line.at(-1));
    if (d > far) [far, at] = [d, i];
  }
  if (far <= OFF) return [line[0], line.at(-1)];
  return [...simplify(line.slice(0, at + 1)).slice(0, -1), ...simplify(line.slice(at))];
}

function stretch(line) {
  const back = [...line].reverse();
  const turned = back.join(" ") < line.join(" ");
  const key = (turned ? back : line).join(" ");
  if (!simple.has(key)) simple.set(key, simplify(turned ? back : line));
  const out = simple.get(key);
  return turned ? [...out].reverse() : out;
}

function outline(ring) {
  let cuts = ring.flatMap((p, i) => (meets.has(p) ? [i] : []));
  if (cuts.length === 0) {
    // Nobody shares a part of it, so any two points far from each other will do, as long as they are always the same.
    const first = ring.indexOf([...ring].sort()[0]);
    const from = xy(ring[first]);
    const far = ring.map((p) => Math.hypot(xy(p)[0] - from[0], xy(p)[1] - from[1]));
    cuts = [first, far.indexOf(Math.max(...far))].sort((a, b) => a - b);
  } else if (cuts.length === 1) cuts.push((cuts[0] + (ring.length >> 1)) % ring.length), cuts.sort((a, b) => a - b);
  const out = [];
  cuts.forEach((from, i) => {
    const to = cuts[(i + 1) % cuts.length];
    const line = to > from ? ring.slice(from, to + 1) : [...ring.slice(from), ...ring.slice(0, to + 1)];
    out.push(...stretch(line).slice(0, -1));
  });
  return out.map(xy);
}

const area = (ring) => ring.reduce((n, [x, y], i) => n + x * ring[(i + 1) % ring.length][1] - ring[(i + 1) % ring.length][0] * y, 0) / 2;
const span = (ring) => [0, 1].map((k) => ring.map((p) => p[k])).map((v) => Math.max(...v) - Math.min(...v));
const middle = (ring) => [0, 1].map((k) => ring.reduce((n, p) => n + p[k], 0) / ring.length);

/** `M10 20l3-4-5 6z`, each point as its step from the one before. */
function draw(ring) {
  let [x, y] = ring[0];
  let steps = "";
  for (const [nx, ny] of ring.slice(1)) {
    for (const n of [nx - x, ny - y]) steps += n < 0 || steps === "" ? n : ` ${n}`;
    [x, y] = [nx, ny];
  }
  return `M${ring[0].join(" ")}l${steps}z`;
}

const places = new Map();
for (const { code, rings } of pieces) {
  if (rings.length === 0) continue;
  const drawn = rings.map(outline).filter((r) => r.length > 2);
  const size = drawn.length > 0 ? Math.abs(area(drawn[0])) : 0;
  const raw = rings[0].map(xy);
  const place = places.get(code) ?? { best: -1, at: [0, 0], size: 0, parts: [] };
  if (size > place.best) Object.assign(place, { best: size, at: middle(raw), size: Math.max(...span(raw)) });
  place.parts.push({ size, d: drawn.map(draw).join("") });
  places.set(code, place);
}

const round = (p) => p.map(Math.round);
const rows = [...places].map(([code, { best, at, size, parts }]) => {
  const d = parts.filter((p) => p.d !== "" && (p.size >= SPECK || p.size === best)).map((p) => p.d).join("");
  return [code, ...round(labels.get(code) ?? at), size, d];
});
const have = new Set(rows.map((r) => r[0]));
const points = [...tiny.map((f) => [codeOf(f), ...f.geometry.coordinates]), ...POINTS];
for (const [code, lon, lat] of points) {
  if (code === null || have.has(code)) continue;
  have.add(code);
  rows.push([code, ...round(equalEarth(lon, lat)), 0, ""]);
}
rows.sort((a, b) => ((a[0] ?? "~") < (b[0] ?? "~") ? -1 : 1));

const text = `[\n${rows.map((r) => JSON.stringify(r)).join(",\n")}\n]\n`;
writeFileSync(OUT, text);
console.log(`${rows.length} places, ${Math.round(text.length / 1024)} KB, map ${MAP.width} x ${MAP.height}`);
