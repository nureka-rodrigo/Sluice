// The downloaded lists: kept in the webview's own cache, read back when the
// app starts, and gone online for only when the user asks.
import { createSignal } from "solid-js";
import { parseCountries, parseHosts, type Countries } from "./lists";

const CACHE = "sluice-lists";
/** Addresses of the public-domain IPtoASN country ranges. */
const BASE = "https://cdn.jsdelivr.net/npm/@ip-location-db/iptoasn-country/iptoasn-country";
export const COUNTRY_URLS = [`${BASE}-ipv4-num.csv`, `${BASE}-ipv6-num.csv`];
/** Steven Black's merged list of ad and malware hosts, MIT licensed. */
export const BLOCKLIST_URLS = ["https://raw.githubusercontent.com/StevenBlack/hosts/master/hosts"];
/** More than any of these files is, so that a wrong answer is not kept. */
const MOST_BYTES = 40_000_000;
const WHEN = "x-sluice-downloaded";

export interface ListState<T> {
  data: T | null;
  /** When it was downloaded, unix milliseconds. */
  at: number | null;
  busy: boolean;
  error: string | null;
}

function list<T>(urls: string[], parse: (texts: string[]) => T, empty: (data: T) => boolean) {
  const [state, setState] = createSignal<ListState<T>>({ data: null, at: null, busy: false, error: null });
  let loaded = false;

  const read = async (responses: Response[]): Promise<T> => {
    const texts = await Promise.all(responses.map((r) => r.text()));
    if (texts.some((t) => t.length > MOST_BYTES)) throw new Error("too large");
    const data = parse(texts);
    if (empty(data)) throw new Error("empty");
    return data;
  };

  /** Read what was downloaded before. */
  const load = async () => {
    if (loaded || typeof caches === "undefined") return;
    loaded = true;
    try {
      const cache = await caches.open(CACHE);
      const found = await Promise.all(urls.map((u) => cache.match(u)));
      if (!found.every((r) => r !== undefined)) return;
      const at = Number(found[0]!.headers.get(WHEN)) || null;
      const data = await read(found as Response[]);
      setState((s) => ({ ...s, data, at }));
    } catch {
      setState((s) => ({ ...s, error: "Could not read the downloaded list. Download it again." }));
    }
  };

  const download = async () => {
    if (state().busy) return;
    setState((s) => ({ ...s, busy: true, error: null }));
    try {
      const got = await Promise.all(
        urls.map(async (u) => {
          const r = await fetch(u, { cache: "no-store" });
          if (!r.ok) throw new Error(`${r.status}`);
          return r;
        }),
      );
      const copies = got.map((r) => r.clone());
      const data = await read(got);
      const at = Date.now();
      // Kept only once it has been read whole.
      const cache = await caches.open(CACHE);
      for (let i = 0; i < urls.length; i++) {
        const body = await copies[i].blob();
        await cache.put(urls[i], new Response(body, { headers: { [WHEN]: String(at) } }));
      }
      loaded = true;
      setState({ data, at, busy: false, error: null });
    } catch {
      setState((s) => ({ ...s, busy: false, error: "The download did not work. Check the connection and try again." }));
    }
  };

  const remove = async () => {
    try {
      const cache = await caches.open(CACHE);
      await Promise.all(urls.map((u) => cache.delete(u)));
      setState({ data: null, at: null, busy: false, error: null });
    } catch {
      setState((s) => ({ ...s, error: "Could not remove the list." }));
    }
  };

  return { state, load, download, remove };
}

export const countryList = list<Countries>(
  COUNTRY_URLS,
  ([v4, v6]) => parseCountries(v4, v6),
  (c) => c.v4.codes.length === 0,
);

export const blockList = list<Set<string>>(
  BLOCKLIST_URLS,
  ([hosts]) => parseHosts(hosts),
  (hosts) => hosts.size === 0,
);
