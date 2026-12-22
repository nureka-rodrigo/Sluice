// Per-app limits: which apps may have one and what the screens say about them.
// No Solid or Tauri imports, so Node's type stripping can run the tests.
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

/** `apps`, plus a row for each limited app that has no traffic, so it can be found and unblocked. */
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

/** The line on the Limited apps card, or `null` when nothing is blocked. A block that is off is not counted as one. */
export function blockedNote(reply: LimitsReply | null): string | null {
  const rules = reply?.rules.filter((r) => r.blocked) ?? [];
  const off = rules.filter((r) => !r.active).length;
  const on = rules.length - off;
  const parts = [on ? `${on} blocked` : "", off ? `${off} not in effect` : ""].filter(Boolean);
  return parts.join(" · ") || null;
}

const NO_DAEMON = "Sluice cannot find sluiced.exe.";

/** What to say when blocking or unblocking `name` did not happen. */
export function changeFailed(name: string, block: boolean, result: Elevated): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return `${block ? "Block" : "Unblock"} was cancelled.`;
    case "failed":
      return `Could not ${block ? "block" : "unblock"} ${name} (code ${result.code}).`;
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

export const BLOCK_HINT = "Cuts this program off. Windows still does name lookups and background downloads for it.";
export const STOPPED_NOTE = "Blocked apps stay blocked while the service is stopped.";

export function promptHelper(on: boolean): string {
  return on ? "Windows asks before any block is added or removed." : "Any program you run can block or unblock apps.";
}
