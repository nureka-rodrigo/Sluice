import { type Accessor, createEffect, createSignal, onCleanup } from "solid-js";
import { fetchHistory } from "./historyApi";
import type { HistoryQuery, HistoryReply } from "./types";

/** How often an open range is read again, so its newest bucket fills in. */
const REFRESH_MS = 30_000;

/** What to read. `key` names the range: the reply is dropped when it changes, kept when only the query does (an app filter). */
export interface HistorySpec {
  key: string;
  build: (now: Date) => HistoryQuery;
}

/**
 * The history for `spec`, read now and every 30 s while it stays. `data` is
 * the last reply for the current key (null until it arrives); `failed` is
 * true after a read that did not work, until one does.
 */
export function createHistory(spec: Accessor<HistorySpec | null>, inTauri: boolean) {
  const [data, setData] = createSignal<HistoryReply | null>(null);
  const [failed, setFailed] = createSignal(false);
  let lastKey: string | null = null;

  createEffect(() => {
    const s = spec();
    if (s === null || s.key !== lastKey) {
      setData(null);
      setFailed(false);
    }
    lastKey = s?.key ?? null;
    if (s === null) return;

    let stale = false;
    const load = () =>
      fetchHistory(s.build(new Date()), inTauri).then(
        (reply) => {
          if (stale) return;
          setData(reply);
          setFailed(false);
        },
        () => {
          if (!stale) setFailed(true);
        },
      );
    void load();
    const timer = setInterval(load, REFRESH_MS);
    onCleanup(() => {
      stale = true;
      clearInterval(timer);
    });
  });

  return { data, failed };
}
