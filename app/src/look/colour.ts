// Colour maths for the themes: contrast, how far apart two colours look, and steps in OKLCH.
// No Solid, DOM or Tauri imports, so Node can run the tests.

/** Who is looking. "protan" and "deutan" are the two common kinds of red-green colour blindness. */
export type Sight = "normal" | "protan" | "deutan";

type Triple = [number, number, number];

export interface Oklch {
  /** Lightness, 0 to 1. */
  l: number;
  /** Chroma, 0 for a grey. */
  c: number;
  /** Hue in degrees, 0 to 360. */
  h: number;
}

/** Colour blindness as a change of linear RGB (Machado, Oliveira and Fernandes, 2009, full strength). */
const SEEN_BY: Record<Exclude<Sight, "normal">, [Triple, Triple, Triple]> = {
  protan: [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
  ],
  deutan: [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.01182, 0.04294, 0.968881],
  ],
};

const clamp01 = (v: number) => Math.min(1, Math.max(0, v));
const toLinear = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const toGamma = (v: number) => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);

export function isHex(v: unknown): v is string {
  return typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);
}

function linear(hex: string): Triple {
  const at = (i: number) => toLinear(parseInt(hex.slice(i, i + 2), 16) / 255);
  return [at(1), at(3), at(5)];
}

function toHex(rgb: Triple): string {
  const part = (v: number) =>
    Math.round(toGamma(clamp01(v)) * 255)
      .toString(16)
      .padStart(2, "0");
  return `#${rgb.map(part).join("")}`.toUpperCase();
}

function oklabOf([r, g, b]: Triple): Triple {
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

function linearOf([L, a, b]: Triple): Triple {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

/** WCAG contrast, 1 to 21. */
export function contrast(a: string, b: string): number {
  const luminance = (hex: string) => {
    const [r, g, bl] = linear(hex);
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** How far apart two colours look to someone: the distance in OKLab times 100. */
export function distance(a: string, b: string, sight: Sight): number {
  const seen = (hex: string): Triple => {
    const rgb = linear(hex);
    if (sight === "normal") return oklabOf(rgb);
    const row = (m: Triple) => clamp01(m[0] * rgb[0] + m[1] * rgb[1] + m[2] * rgb[2]);
    const [r, g, bl] = SEEN_BY[sight];
    return oklabOf([row(r), row(g), row(bl)]);
  };
  const [p, q] = [seen(a), seen(b)];
  return 100 * Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2]);
}

export function oklch(hex: string): Oklch {
  const [l, a, b] = oklabOf(linear(hex));
  return { l, c: Math.hypot(a, b), h: ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360 };
}

/** The colour at this lightness, chroma and hue. One no screen can show loses chroma until it can. */
export function fromOklch(l: number, c: number, h: number): string {
  const at = (chroma: number): Triple => {
    const rad = (h * Math.PI) / 180;
    return linearOf([l, chroma * Math.cos(rad), chroma * Math.sin(rad)]);
  };
  const shown = (rgb: Triple) => rgb.every((v) => v >= -0.0005 && v <= 1.0005);
  if (shown(at(c))) return toHex(at(c));
  let [low, high] = [0, c];
  for (let i = 0; i < 24; i++) {
    const mid = (low + high) / 2;
    if (shown(at(mid))) low = mid;
    else high = mid;
  }
  return toHex(at(low));
}

/** A colour between two, by eye: 0 is the first, 1 the second. */
export function mix(a: string, b: string, t: number): string {
  if (t <= 0) return a;
  if (t >= 1) return b;
  const [p, q] = [oklabOf(linear(a)), oklabOf(linear(b))];
  return toHex(linearOf([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t]));
}

/** The first of these text colours that can be read on `ground`. If none can, black or white. */
export function readableOn(ground: string, candidates: string[], least = 4.5): string {
  const found = candidates.find((c) => contrast(c, ground) >= least);
  if (found) return found;
  return contrast("#FFFFFF", ground) >= contrast("#000000", ground) ? "#FFFFFF" : "#000000";
}
