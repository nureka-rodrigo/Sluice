// Reading history from the service, and saving exports. Talks to Tauri, or
// to made-up data in a plain browser.
import { invoke } from "@tauri-apps/api/core";
import { demoHistory, demoRecent, demoTraffic } from "./demo";
import type { HistoryQuery, HistoryReply, RecentReply, TrafficQuery, TrafficReply } from "./types";

/** The service's answer to `query`; in a plain browser, made-up history. Rejects when the service cannot answer. */
export async function fetchHistory(query: HistoryQuery, inTauri: boolean): Promise<HistoryReply> {
  if (!inTauri) return demoHistory(query);
  return invoke<HistoryReply>("history_query", { query });
}

/** The service's traffic analytics for `query`; in a plain browser, made-up data. Rejects when the service cannot answer. */
export async function fetchTraffic(query: TrafficQuery, inTauri: boolean): Promise<TrafficReply> {
  if (!inTauri) return demoTraffic(query);
  return invoke<TrafficReply>("traffic_query", { query });
}

/** The last few minutes of total traffic in five-second buckets, with each app's rates if `rates`; in a plain browser, made-up data. Rejects when the service cannot answer. */
export async function fetchRecent(inTauri: boolean, rates = false): Promise<RecentReply> {
  if (!inTauri) return demoRecent();
  return invoke<RecentReply>("recent_query", { rates });
}

/**
 * Save `text` as a file called `name`. In the app it goes to the Downloads
 * folder and the full path comes back. In a plain browser it downloads, and
 * the result is just the name.
 */
export async function saveExport(name: string, text: string, inTauri: boolean): Promise<string> {
  if (inTauri) return invoke<string>("save_export", { name, text });
  const url = URL.createObjectURL(new Blob([text], { type: name.endsWith(".json") ? "application/json" : "text/csv;charset=utf-8" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
  return name;
}
