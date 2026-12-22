// Per-app limits: which apps may have one and what the screens say about them.
// No Solid or Tauri imports, so Node's type stripping can run the tests.
import { formatRate, type RateUnit } from "./format.ts";
import type { AppStat, Elevated, LimitsReply, LimitStatus } from "./types";

/** As `limitable` in sluice-core. The service decides: this only hides switches. */
const MAX_PATH_CHARS = 1024;
const NEVER = ["svchost.exe", "sluiced.exe", "sluice-app.exe", "sluice.exe"];

export function limitable(app: string): boolean {
  if ([...app].length > MAX_PATH_CHARS || /\p{Cc}/u.test(app)) return false;
  const [drive, ...parts] = app.split("\\");
  if (!/^[a-z]:$/i.test(drive) || parts.length === 0) return false;
  if (parts.some((p) => p === "" || /[. ]$/.test(p) || /["/:*?<>|]/.test(p))) return false;
  return !NEVER.includes(parts[parts.length - 1].toLowerCase());
}

export function limitOf(reply: LimitsReply | null, app: string): LimitStatus | undefined {
  return reply?.rules.find((r) => r.app === app);
}

/** `apps`, plus a row for each limited app that has no traffic, so its limit can be found and lifted. */
export function withLimited(apps: AppStat[], reply: LimitsReply | null): AppStat[] {
  if (!reply) return apps;
  const listed = new Set(apps.map((a) => a.app));
  const idle = reply.rules
    .filter((r) => !listed.has(r.app))
    .map((r) => ({
      app: r.app,
      name: r.name,
      pids: [],
      rate: { up_bps: 0, down_bps: 0 },
      total: { up: 0, down: 0 },
    }));
  return idle.length ? [...apps, ...idle] : apps;
}

/** The counts in the Top apps header, or `null` with no limits. A limit that is off is not counted as one. */
export function limitsNote(reply: LimitsReply | null): string | null {
  const rules = reply?.rules ?? [];
  const blocked = rules.filter((r) => r.blocked && r.active).length;
  const capped = rules.filter((r) => r.up_bps !== null && r.cap_active).length;
  const off = rules.filter((r) => (r.blocked && !r.active) || (r.up_bps !== null && !r.cap_active)).length;
  const parts = [
    blocked ? `${blocked} blocked` : "",
    capped ? `${capped} capped` : "",
    off ? `${off} not in effect` : "",
  ].filter(Boolean);
  return parts.join(" · ") || null;
}

/** Caps offered as one click, in bytes per second. */
export const CAP_PRESETS = [32_000, 125_000, 250_000, 625_000, 1_250_000];
// As MIN_CAP_BPS and MAX_CAP_BPS in sluice-core. The service decides.
const MIN_CAP = 8_000;
const MAX_CAP = 1_250_000_000;
/** The slider stops at 1 Gbps. The number field goes on to the highest cap. */
const SLIDER_CAP = 125_000_000;
const SLIDER_STEPS = 1000;

/** What a cap chip says. */
export function capLabel(bps: number | null, unit: RateUnit): string {
  return bps === null ? "No cap" : `↑ ${formatRate(bps, unit).replace(".0 ", " ")}`;
}

/** Bytes per second in one of the number field's units, Mbps or MB/s. */
function fieldUnit(unit: RateUnit): number {
  return unit === "bytes" ? 1_000_000 : 125_000;
}

/** The cap typed into the number field, or `null` when it is not one. */
export function capFromField(text: string, unit: RateUnit): number | null {
  const typed = text.trim();
  if (!/^(\d+(\.\d*)?|\.\d+)$/.test(typed)) return null;
  const bps = Math.round(Number(typed) * fieldUnit(unit));
  return bps >= MIN_CAP && bps <= MAX_CAP ? bps : null;
}

export function capToField(bps: number, unit: RateUnit): string {
  return String(Number((bps / fieldUnit(unit)).toFixed(3)));
}

/** The slider is logarithmic, so low caps are as easy to pick as high ones. */
export function capFromSlider(pos: number): number {
  const bps = MIN_CAP * (SLIDER_CAP / MIN_CAP) ** (pos / SLIDER_STEPS);
  return Number(bps.toPrecision(3));
}

export function sliderFromCap(bps: number): number {
  const pos = Math.round((SLIDER_STEPS * Math.log(bps / MIN_CAP)) / Math.log(SLIDER_CAP / MIN_CAP));
  return Math.min(SLIDER_STEPS, Math.max(0, pos || 0));
}

const NO_DAEMON = "Sluice cannot find sluiced.exe.";

const FAILED_WORDS = {
  block: { done: "Block", undone: "block" },
  unblock: { done: "Unblock", undone: "unblock" },
  cap: { done: "Cap", undone: "cap" },
  uncap: { done: "Removing the cap", undone: "remove the cap on" },
};

/** What to say when a change to `name`'s limits did not happen. */
export function changeFailed(name: string, change: keyof typeof FAILED_WORDS, result: Elevated): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return `${FAILED_WORDS[change].done} was cancelled.`;
    case "failed":
      return `Could not ${FAILED_WORDS[change].undone} ${name} (code ${result.code}).`;
    case "no_daemon_exe":
      return NO_DAEMON;
  }
}

/** The same for the approval setting. */
export function promptFailed(result: Elevated): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return "The change was cancelled.";
    case "failed":
      return `Could not change the setting (code ${result.code}).`;
    case "no_daemon_exe":
      return NO_DAEMON;
  }
}

/** What to say when a block was accepted and is still not in effect. */
export function blockDidNothing(reply: LimitsReply | null, app: string): string | null {
  const rule = limitOf(reply, app);
  if (!rule || rule.active) return null;
  return reply?.problem ?? "Block is not in effect.";
}

/** The same for a cap. */
export function capDidNothing(reply: LimitsReply | null, app: string): string | null {
  const rule = limitOf(reply, app);
  if (!rule || rule.up_bps === null || rule.cap_active) return null;
  return reply?.cap_problem ?? "Cap is not in effect.";
}

export const BLOCK_HINT = "Cuts this program off. Windows still does name lookups and background downloads for it.";
export const STOPPED_NOTE = "Blocked and capped apps stay limited while the service is stopped.";

export function promptHelper(on: boolean): string {
  return on
    ? "Windows asks before any block or cap is added or removed."
    : "Any program you run can change blocks and caps.";
}
