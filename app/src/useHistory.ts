import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";
import { fetchHistory, fetchRecent, fetchTraffic } from "./historyApi";
import type { HistoryQuery, RecentReply, TrafficQuery, TrafficReply } from "./types";

/** How often an open range is read again, so its newest bucket fills in. */
const REFRESH_MS = 30_000;
/** The Traffic screen follows the minute in progress, so it reads far more often. */
const TRAFFIC_REFRESH_MS = 2_000;

/** What to read. `key` names the range; a reply for another key is stale until the new one arrives. */
export interface Spec<Q> {
  key: string;
  build: (now: Date) => Q;
}

export type HistorySpec = Spec<HistoryQuery>;

interface Entry<R> {
  key: string;
  /** Bucket length of the reply, in seconds. */
  bucket: number;
  reply: R;
}

/**
 * The history for `spec`, read now and every 30 s while it stays (the traffic
 * analytics every 2 s, as they follow the minute in progress).
 *
 * Switching to another key keeps the previous reply (`data`, with its own
 * `bucket`) until the new one arrives, so a quick answer swaps in with no
 * blank or spinner in between. `fresh` is false meanwhile, for a screen that
 * wants to show it is waiting. `data` is null only before the first reply,
 * or after a read for a new key failed. `failed` is true after a read that
 * did not work, until one does.
 */
export function createHistory(spec: Accessor<HistorySpec | null>, inTauri: boolean) {
  return createReading(
    spec,
    (query: HistoryQuery) => fetchHistory(query, inTauri),
    (query) => query.bucket_secs,
    () => REFRESH_MS,
  );
}

/** The traffic analytics for `spec`, read the same way. The bucket is the one the service used, which may be coarser than asked. */
/** The last few minutes in fine buckets, read at the live rate. `spec` gives the key only: there is no query. */
export function createRecent(spec: Accessor<Spec<null> | null>, inTauri: boolean) {
  return createReading(
    spec,
    () => fetchRecent(inTauri),
    (_query, reply: RecentReply) => reply.bucket_secs,
    () => TRAFFIC_REFRESH_MS,
  );
}

export function createTraffic(
  spec: Accessor<Spec<TrafficQuery> | null>,
  inTauri: boolean,
  /** How often to read again. Defaults to the live rate; a slower rate suits a reading that only backs a strip. */
  refreshMs: Accessor<number> = () => TRAFFIC_REFRESH_MS,
) {
  return createReading(
    spec,
    (query: TrafficQuery) => fetchTraffic(query, inTauri),
    (_query, reply: TrafficReply) => reply.bucket_secs,
    refreshMs,
  );
}

function createReading<Q, R>(
  spec: Accessor<Spec<Q> | null>,
  read: (query: Q) => Promise<R>,
  bucketOf: (query: Q, reply: R) => number,
  refreshMs: Accessor<number>,
) {
  const [entry, setEntry] = createSignal<Entry<R> | null>(null);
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
    // One read at a time: a slow answer must not pile up behind a fast timer.
    let busy = false;
    const load = () => {
      if (busy) return Promise.resolve();
      busy = true;
      const query = s.build(new Date());
      return read(query).then(
        (reply) => {
          busy = false;
          if (stale) return;
          setEntry({ key: s.key, bucket: bucketOf(query, reply), reply });
          setFailed(false);
        },
        () => {
          busy = false;
          if (stale) return;
          // Another range's numbers must not sit under this range's label.
          if (entry()?.key !== s.key) setEntry(null);
          setFailed(true);
        },
      );
    };
    void load();
    const timer = setInterval(load, refreshMs());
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
