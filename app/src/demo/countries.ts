// Development only: a made-up country list, as the download gives it. The programs of the made-up PC are on addresses
// for documentation, which no country has.

const num = (a: number, b: number, c: number, d: number) => ((a * 256 + b) * 256 + c) * 256 + d;

/** Sixteen addresses each. One is left out, so that something cannot be placed. */
const IN_BLOCKS: [first: number, codes: string][] = [
  [num(192, 0, 2, 0), "US DE -- NL FR SE US GB JP AU BR IN ZA CA SG KR"],
  [num(198, 51, 100, 0), "GB US IE NL FR MT DE BE SE JP FI NO US AU NZ BR"],
  [num(203, 0, 113, 0), "US IE SG DE US US JP IE CA IN US BR US HK US CZ"],
];

export function countryFiles(): [string, string] {
  // The app only takes a list as long as a real one.
  const v4 = Array.from({ length: 50_000 }, (_, i) => `${num(1, 0, 0, 0) + i * 256},${num(1, 0, 0, 0) + i * 256 + 255},AU`);
  v4.push(`${num(8, 8, 8, 0)},${num(8, 8, 8, 255)},US`);
  for (const [first, codes] of IN_BLOCKS) {
    codes.split(" ").forEach((code, i) => code !== "--" && v4.push(`${first + i * 16},${first + i * 16 + 15},${code}`));
  }
  const six = 0x20010db8n << 96n;
  const v6 = Array.from({ length: 10_000 }, (_, i) => `${six + (BigInt(i) << 64n)},${six + (BigInt(i + 1) << 64n) - 1n},SE`);
  return [v4.join("\n"), v6.join("\n")];
}
