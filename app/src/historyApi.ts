// Reading history from the service, and saving exports.
import { invoke } from "@tauri-apps/api/core";
import { onLocalDays } from "./historyData.ts";
import type { HistoryQuery, HistoryReply, RecentReply, TrafficQuery, TrafficReply } from "./types";

/** The service's answer to `query`. Rejects when the service cannot answer. */
export async function fetchHistory(query: HistoryQuery): Promise<HistoryReply> {
  return onLocalDays(await invoke<HistoryReply>("history_query", { query }), query.bucket_secs);
}

/** The service's traffic analytics for `query`. Rejects when the service cannot answer. */
export async function fetchTraffic(query: TrafficQuery): Promise<TrafficReply> {
  const reply = await invoke<TrafficReply>("traffic_query", { query });
  return onLocalDays(reply, reply.bucket_secs);
}

/** The last few minutes of total traffic in five-second buckets, with each app's rates if `rates`. Rejects when the service cannot answer. */
export function fetchRecent(rates = false): Promise<RecentReply> {
  return invoke<RecentReply>("recent_query", { rates });
}

/** Save `text` as a file called `name` in the Downloads folder. Resolves to its full path. */
export function saveExport(name: string, text: string): Promise<string> {
  return invoke<string>("save_export", { name, text });
}
