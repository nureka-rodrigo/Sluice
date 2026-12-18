import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";
import { fetchHistory } from "./historyApi";
import type { HistoryQuery, HistoryReply } from "./types";

/** How often an open range is read again, so its newest bucket fills in. */
const REFRESH_MS = 30_000;

/** What to read. `key` names the range; a reply for another key is stale until the new one arrives. */
export interface HistorySpec {
  key: string;
  build: (now: Date) => HistoryQuery;
}

interface Entry {
  key: string;
  /** Bucket length of the query that produced `reply`, in seconds. */
  bucket: number;
  reply: HistoryReply;
}

/**
 * The history for `spec`, read now and every 30 s while it stays.
 *
 * Switching to another key keeps the previous reply (`data`, with its own
 * `bucket`) until the new one arrives, so a quick answer swaps in with no
 * blank or spinner in between. `fresh` is false meanwhile, for a screen that
 * wants to show it is waiting. `data` is null only before the first reply,
 * or after a read for a new key failed. `failed` is true after a read that
 * did not work, until one does.
 */
export function createHistory(spec: Accessor<HistorySpec | null>, inTauri: boolean) {
  const [entry, setEntry] = createSignal<Entry | null>(null);
  const [failed, setFailed] = createSignal(false);
  let lastKey: string | null = null;

  createEffect(() => {
    const s = spec();
    if (s === null) {
      setEntry(null);
      setFailed(false);
      lastKey = null;
      return;
    }
    if (s.key !== lastKey) setFailed(false);
    lastKey = s.key;

    let stale = false;
    const load = () => {
      const query = s.build(new Date());
      return fetchHistory(query, inTauri).then(
        (reply) => {
          if (stale) return;
          setEntry({ key: s.key, bucket: query.bucket_secs, reply });
          setFailed(false);
        },
        () => {
          if (stale) return;
          // Another range's numbers must not sit under this range's label.
          if (entry()?.key !== s.key) setEntry(null);
          setFailed(true);
        },
      );
    };
    void load();
    const timer = setInterval(load, REFRESH_MS);
    onCleanup(() => {
      stale = true;
      clearInterval(timer);
    });
  });

  return {
    data: () => entry()?.reply ?? null,
    bucket: () => entry()?.bucket ?? 0,
    fresh: () => {
      const e = entry();
      return e !== null && e.key === spec()?.key;
    },
    failed,
  };
}
