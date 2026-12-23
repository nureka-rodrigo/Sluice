// What the ping log says. No Solid, DOM or Tauri imports, so Node can run the tests.
import { formatClock } from "./format.ts";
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

/** The line in a word or two, for where there is no room for more. `null` until it is known. */
export function pingSign(view: PingView | null): string | null {
  if (view === null) return null;
  if (!view.on) return "Off";
  return view.last === null || view.unanswered ? "On" : msText(view.last.internet_ms);
}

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

/** One stretch of the way out: whether answers come back over it. */
export type Link = "whole" | "broken" | "unknown";

/**
 * The way to the router, and from there to the internet. `unanswered` is whether nothing on the
 * internet has answered on this network, which some networks do on purpose.
 */
export function links(last: PingSample | null, unanswered: boolean): { router: Link; internet: Link } {
  if (last === null) return { router: "unknown", internet: "unknown" };
  // An answer from further out came through the router.
  if (last.internet_ms !== null) return { router: "whole", internet: "whole" };
  if (last.router_ms !== null) return { router: "whole", internet: unanswered ? "unknown" : "broken" };
  return { router: "broken", internet: "unknown" };
}

/** The last hour in one line. */
export function hourText(minutes: PingMinute[]): string {
  const loss = lossText(minutes);
  if (loss === null) return "Nothing measured yet";
  const answered = minutes.reduce((n, m) => n + m.sent - m.lost, 0);
  if (answered === 0) return "No answer";
  const sum = minutes.reduce((n, m) => n + m.sum_ms, 0);
  return `${msText(Math.round(sum / answered))} on average, ${loss === "0%" ? "none" : loss} lost`;
}

/** One of the last 60 minutes, the oldest being 0. */
export function minuteText(minutes: PingMinute[], i: number, now: number): string {
  const at = Math.floor(now / 60) * 60 - (59 - i) * 60;
  const m = minutes.find((x) => x.at === at);
  const answered = m ? m.sent - m.lost : 0;
  const what = !m || m.sent === 0 ? "not measured" : answered === 0 ? "no answer" : msText(Math.round(m.sum_ms / answered));
  return `${formatClock(at * 1000)}: ${what}${m && m.lost > 0 && answered > 0 ? `, ${m.lost} of ${m.sent} lost` : ""}`;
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
  // The last ping lost was still within the dropout.
  const secs = d.to - d.from + 5;
  const long = secs < 90 ? `${secs} s` : `${Math.round(secs / 60)} min`;
  return `${formatClock(d.from * 1000)}, for ${long}. ${SIDES[d.side]}`;
}
