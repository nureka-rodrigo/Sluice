// What the connection card says.
import { areaPath } from "./scrubberData.ts";

export interface PingSample {
  at: number;
  /** `null` without an answer. */
  router_ms: number | null;
  internet_ms: number | null;
}

export interface PingMinute {
  at: number;
  sent: number;
  lost: number;
  sum_ms: number;
}

export interface Dropout {
  from: number;
  to: number;
  side: "beyond" | "local" | "unknown";
}

export interface PingView {
  on: boolean;
  last: PingSample | null;
  /** Nothing on the internet has answered on this network. */
  unanswered: boolean;
  minutes: PingMinute[];
  dropouts: Dropout[];
}

export const msText = (ms: number | null | undefined) => (ms === null || ms === undefined ? "no answer" : `${Math.max(ms, 1)} ms`);

/** A round trip, `null` with no answer, under way, or never sent. */
export type HostPing = number | null | "wait" | "failed";

/** What a connection's ping button says: nothing yet, under way, or the result. */
export function hostPingText(result: HostPing | undefined): string {
  if (result === undefined) return "Ping";
  if (result === "wait") return "Pinging…";
  if (result === "failed") return "Could not ping";
  return result === null ? "No answer" : msText(result);
}

/** The share of pings lost, as text, or `null` with none sent. */
export function lossText(minutes: PingMinute[]): string | null {
  const sent = minutes.reduce((n, m) => n + m.sent, 0);
  if (sent === 0) return null;
  const share = (minutes.reduce((n, m) => n + m.lost, 0) / sent) * 100;
  if (share === 0) return "0%";
  return share < 1 ? "under 1%" : `${Math.round(share)}%`;
}

/** The average ping of each of the last 60 minutes, 0 where there is none. */
export function hourSeries(minutes: PingMinute[], now: number): number[] {
  const last = Math.floor(now / 60) * 60;
  const out = new Array<number>(60).fill(0);
  for (const m of minutes) {
    const i = 59 - Math.round((last - m.at) / 60);
    const answered = m.sent - m.lost;
    if (i >= 0 && i < 60 && answered > 0) out[i] = m.sum_ms / answered;
  }
  return out;
}

/** Which of the last 60 minutes lost a ping, oldest first. */
export function lostMinutes(minutes: PingMinute[], now: number): number[] {
  const last = Math.floor(now / 60) * 60;
  return minutes
    .filter((m) => m.lost > 0)
    .map((m) => 59 - Math.round((last - m.at) / 60))
    .filter((i) => i >= 0 && i < 60);
}

export const hourPath = (minutes: PingMinute[], now: number, w: number, h: number) => areaPath(hourSeries(minutes, now), w, h);

const SIDES = {
  beyond: "Your router answered, the internet did not.",
  local: "Your router did not answer either.",
  unknown: "The internet did not answer.",
};

/** One dropout: when, how long, and on which side. */
export function dropoutText(d: Dropout): string {
  const time = new Date(d.from * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  // The last ping lost was still within the dropout.
  const secs = d.to - d.from + 5;
  const long = secs < 90 ? `${secs} s` : `${Math.round(secs / 60)} min`;
  return `${time}, for ${long}. ${SIDES[d.side]}`;
}
