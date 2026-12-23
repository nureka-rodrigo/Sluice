import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";
import { fetchHistory, fetchTraffic } from "./historyApi";
import type { HistoryQuery, TrafficQuery, TrafficReply } from "./types";

/** How often an open range is read again, so its newest bucket fills in. */
const REFRESH_MS = 30_000;
/** Traffic follows the minute in progress, so it is read far more often. */
const TRAFFIC_REFRESH_MS = 2_000;
/** A read that failed is tried again this soon, whatever the pace. */
const RETRY_MS = 5_000;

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
export function createHistory(spec: Accessor<HistorySpec | null>) {
  return createReading(
    spec,
    fetchHistory,
    (query) => query.bucket_secs,
    () => REFRESH_MS,
  );
}

/** The traffic analytics for `spec`, read the same way. The bucket is the one the service used, which may be coarser than asked. */
export function createTraffic(
  spec: Accessor<Spec<TrafficQuery> | null>,
  /** How often to read again. Defaults to the live rate; a slower rate suits a reading that only backs a strip. */
  refreshMs: Accessor<number> = () => TRAFFIC_REFRESH_MS,
) {
  return createReading(
    spec,
    fetchTraffic,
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

    const every = refreshMs();
    let stale = false;
    let timer: ReturnType<typeof setTimeout>;
    // One read at a time: the next waits for the answer, however slow it is.
    const next = (ms: number) => (timer = setTimeout(load, ms));
    const load = () => {
      const query = s.build(new Date());
      read(query).then(
        (reply) => {
          if (stale) return;
          setEntry({ key: s.key, bucket: bucketOf(query, reply), reply });
          setFailed(false);
          next(every);
        },
        () => {
          if (stale) return;
          // Another range's numbers must not sit under this range's label.
          if (entry()?.key !== s.key) setEntry(null);
          setFailed(true);
          next(Math.min(every, RETRY_MS));
        },
      );
    };
    load();
    onCleanup(() => {
      stale = true;
      clearTimeout(timer);
    });
  });

  return {
    data: () => entry()?.reply ?? null,
    /** Names what `data` was read for. */
    key: () => entry()?.key ?? "",
    bucket: () => entry()?.bucket ?? 0,
    fresh: () => {
      const e = entry();
      return e !== null && e.key === spec()?.key;
    },
    failed,
  };
}
