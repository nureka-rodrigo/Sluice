// The lists the user may download, read and searched here. Nothing in this
// file goes online.

/** Ranges of addresses and the country of each, sorted as the file is. */
export interface Ranges<T extends number | bigint> {
  starts: ArrayLike<T>;
  ends: ArrayLike<T>;
  codes: string[];
}

export interface Countries {
  v4: Ranges<number>;
  /** By the first 64 bits, which is finer than these ranges are cut. */
  v6: Ranges<bigint>;
}

/** Lines handled before the screen is given a turn. */
const CHUNK = 20_000;

/** Every line of `text`, without holding the screen up for long. */
async function eachLine(text: string, take: (line: string) => void): Promise<void> {
  let count = 0;
  for (let from = 0; from < text.length; ) {
    let to = text.indexOf("\n", from);
    if (to < 0) to = text.length;
    take(text.slice(from, to));
    from = to + 1;
    if (++count % CHUNK === 0) await new Promise((done) => setTimeout(done, 0));
  }
}

/** Lines of `first,last,CC` with the addresses as numbers. */
async function rows<T>(csv: string, number: (text: string) => T, codes: Map<string, string>) {
  const starts: T[] = [];
  const ends: T[] = [];
  const of: string[] = [];
  await eachLine(csv, (line) => {
    const [first, last, code] = line.trim().split(",");
    if (!/^\d+$/.test(first) || !/^\d+$/.test(last ?? "") || !/^[A-Z]{2}$/.test(code ?? "")) return;
    starts.push(number(first));
    ends.push(number(last));
    // One string for each country, not one for each range.
    of.push(codes.get(code) ?? (codes.set(code, code), code));
  });
  return { starts, ends, codes: of };
}

export async function parseCountries(v4: string, v6: string): Promise<Countries> {
  const codes = new Map<string, string>();
  const four = await rows(v4, Number, codes);
  const six = await rows(v6, (text) => BigInt(text) >> 64n, codes);
  return {
    v4: { starts: Uint32Array.from(four.starts), ends: Uint32Array.from(four.ends), codes: four.codes },
    v6: { starts: BigUint64Array.from(six.starts), ends: BigUint64Array.from(six.ends), codes: six.codes },
  };
}

function v4Number(text: string): number | null {
  const parts = text.split(".");
  if (parts.length !== 4 || !parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) < 256)) return null;
  return parts.reduce((n, p) => n * 256 + Number(p), 0);
}

/** An address as the number its ranges are searched by, or `null` if it is not one. */
export function parseIp(text: string): { v4: number } | { v6: bigint } | null {
  if (!text.includes(":")) {
    const v4 = v4Number(text);
    return v4 === null ? null : { v4 };
  }
  let body = text.split("%")[0].toLowerCase();
  // A dotted ending stands for the last two groups.
  const dotted = body.match(/:(\d+\.\d+\.\d+\.\d+)$/);
  if (dotted) {
    const n = v4Number(dotted[1]);
    if (n === null) return null;
    body = `${body.slice(0, -dotted[1].length)}${Math.floor(n / 65536).toString(16)}:${(n % 65536).toString(16)}`;
  }
  const halves = body.split("::");
  if (halves.length > 2) return null;
  const head = halves[0] ? halves[0].split(":") : [];
  const tail = halves[1] ? halves[1].split(":") : [];
  const gap = 8 - head.length - tail.length;
  if (halves.length === 2 ? gap < 1 : gap !== 0) return null;
  const groups = [...head, ...Array<string>(halves.length === 2 ? gap : 0).fill("0"), ...tail];
  if (!groups.every((g) => /^[0-9a-f]{1,4}$/.test(g))) return null;
  // An IPv4 address written as IPv6.
  if (groups.slice(0, 5).every((g) => Number(`0x${g}`) === 0) && groups[5] === "ffff") {
    return { v4: Number(`0x${groups[6]}`) * 65536 + Number(`0x${groups[7]}`) };
  }
  return { v6: groups.slice(0, 4).reduce((n, g) => (n << 16n) | BigInt(`0x${g}`), 0n) };
}

function find<T extends number | bigint>(ranges: Ranges<T>, at: T): string | null {
  let low = 0;
  let high = ranges.codes.length - 1;
  while (low <= high) {
    const mid = (low + high) >> 1;
    if (at < ranges.starts[mid]) high = mid - 1;
    else if (at > ranges.ends[mid]) low = mid + 1;
    else return ranges.codes[mid];
  }
  return null;
}

/** The two-letter country of an address, or `null` when the list has none. */
export function countryOf(countries: Countries, ip: string): string | null {
  const at = parseIp(ip);
  if (at === null) return null;
  return "v4" in at ? find(countries.v4, at.v4) : find(countries.v6, at.v6);
}

const regions = new Intl.DisplayNames(["en"], { type: "region" });

/** "Australia" for "AU". */
export function countryName(code: string): string {
  try {
    return regions.of(code) ?? code;
  } catch {
    return code;
  }
}

/** The names a hosts file sends nowhere, lower-cased. */
export async function parseHosts(text: string): Promise<Set<string>> {
  const found = new Set<string>();
  await eachLine(text, (line) => {
    const [address, name] = line.split("#")[0].trim().toLowerCase().split(/\s+/);
    // The list's own lines: its other entries are the file's usual ones for this PC.
    if (address === "0.0.0.0" && name && name !== "0.0.0.0") found.add(name);
  });
  return found;
}

/** Whether `host` is on the list, by exactly that name, as a hosts file works. */
export function isListed(hosts: ReadonlySet<string>, host: string): boolean {
  return hosts.has(host.toLowerCase().replace(/\.$/, ""));
}
