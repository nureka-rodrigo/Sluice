// The downloaded lists: kept in the webview's own cache, read back when a
// screen needs them, and downloaded only when the user asks.
import { createSignal } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { parseCountries, parseHosts, type Countries } from "./lists";

const CACHE = "sluice-lists";
const WHEN = "x-sluice-downloaded";
/** Between the files of a list, which are kept as one entry. */
const BREAK = "\n#--sluice--#\n";

export interface ListState<T> {
  data: T | null;
  /** When it was downloaded, unix milliseconds, or `null` when it is not there. */
  at: number | null;
  busy: boolean;
  error: string | null;
}

function list<T>(name: "countries" | "hosts", parse: (texts: string[]) => Promise<T | null>) {
  const [state, setState] = createSignal<ListState<T>>({ data: null, at: null, busy: false, error: null });
  // Only a name for the cache to file it under, nothing is asked of it.
  const key = `https://lists.sluice.invalid/${name}`;
  let reading: Promise<void> | null = null;

  const entry = async () => (typeof caches === "undefined" ? undefined : (await caches.open(CACHE)).match(key));

  /** Note whether it was downloaded, without reading it. */
  const stamp = async () => {
    try {
      const found = await entry();
      const at = Number(found?.headers.get(WHEN)) || null;
      if (at !== null) setState((s) => ({ ...s, at }));
    } catch {
      // Then it shows as not downloaded.
    }
  };

  /** Read what was downloaded before. */
  const load = () =>
    (reading ??= (async () => {
      try {
        const found = await entry();
        if (!found) return;
        const at = Number(found.headers.get(WHEN)) || null;
        const data = await parse((await found.text()).split(BREAK));
        if (data === null) throw new Error("unreadable");
        // Unless a download or a removal came first.
        setState((s) => (s.data === null && !s.busy ? { ...s, data, at } : s));
      } catch {
        setState((s) => ({ ...s, at: s.at ?? 0, error: "Could not read the downloaded list. Download it again." }));
      }
    })());

  const download = async () => {
    if (state().busy) return;
    setState((s) => ({ ...s, busy: true, error: null }));
    let texts: string[];
    let data: T | null;
    try {
      texts = await invoke<string[]>("list_fetch", { name });
      data = await parse(texts);
      if (data === null) throw new Error("unreadable");
    } catch {
      setState((s) => ({ ...s, busy: false, error: "The download did not work. Check the connection and try again." }));
      return;
    }
    const at = Date.now();
    let error: string | null = null;
    try {
      // One entry, so that it is all the old list or all the new one.
      await (await caches.open(CACHE)).put(key, new Response(texts.join(BREAK), { headers: { [WHEN]: String(at) } }));
    } catch {
      error = "Downloaded, but it could not be kept for next time.";
    }
    reading = Promise.resolve();
    setState({ data, at, busy: false, error });
  };

  const remove = async () => {
    if (state().busy) return;
    try {
      await (await caches.open(CACHE)).delete(key);
      reading = null;
      setState({ data: null, at: null, busy: false, error: null });
    } catch {
      setState((s) => ({ ...s, error: "Could not remove the list." }));
    }
  };

  return { state, stamp, load, download, remove };
}

export const countryList = list<Countries>("countries", async ([v4, v6]) => {
  const found = await parseCountries(v4 ?? "", v6 ?? "");
  // Far fewer than these files hold means they are not the files.
  return found.v4.codes.length < 50_000 || found.v6.codes.length < 10_000 ? null : found;
});

export const blockList = list<Set<string>>("hosts", async ([hosts]) => {
  const found = await parseHosts(hosts ?? "");
  return found.size < 10_000 ? null : found;
});
