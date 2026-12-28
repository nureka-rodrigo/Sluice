// Per-app limits: which apps may have one and what the screens say about them.
// No Solid or Tauri imports, so Node's type stripping can run the tests.
import { alertWhen } from "./alerts.ts";
import type { RateUnit } from "./format.ts";
import { PLATFORM } from "./platform.ts";
import type { AppStat, Elevated, LimitStatus, LimitsReply, LockdownRules, Profile } from "./types";

/** As `limitable` in sluice-core. The service decides: this only hides switches. */
const MAX_PATH_CHARS = 1024;
const NEVER = ["svchost.exe", "sluiced.exe", "sluice-app.exe", "sluice.exe"];
const NEVER_LINUX = ["sluiced", "sluice-app", "sluice"];
/** Programs of a Linux system that keep it online and let people sign in. */
const NEEDED = new Set(
  ("NetworkManager wpa_supplicant iwd dhclient dhcpcd dnsmasq systemd init dbus-daemon dbus-broker dbus-broker-launch " +
    "login su sudo sudo-rs pkexec polkitd polkit-agent-helper-1 unix_chkpwd sssd sssd_be sshd sshd-session sshd-auth " +
    "gdm gdm3 gdm-session-worker sddm sddm-helper lightdm agetty").split(" "),
);

const fileOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);

function needed(path: string): boolean {
  const system = /^\/(usr|bin|sbin|lib|lib64)\//.test(path) && !path.startsWith("/usr/local/");
  return system && (NEEDED.has(fileOf(path)) || path.includes("/lib/systemd/"));
}

export function limitable(app: string): boolean {
  if ([...app].length > MAX_PATH_CHARS || /\p{Cc}/u.test(app)) return false;
  if (app.startsWith("/")) {
    const odd = app.slice(1).split("/").some((p) => p === "" || p === "." || p === "..");
    return !odd && !NEVER_LINUX.includes(fileOf(app)) && !needed(app);
  }
  const [drive, ...parts] = app.split("\\");
  if (!/^[a-z]:$/i.test(drive) || parts.length === 0) return false;
  if (parts.some((p) => p === "" || /[. ]$/.test(p) || /["/:*?<>|]/.test(p))) return false;
  return !NEVER.includes(parts[parts.length - 1].toLowerCase());
}

/** Why this app is never limited, or `null` when it can be. */
export function whyNever(app: string): string | null {
  if (limitable(app)) return null;
  const exe = app.slice(app.lastIndexOf("\\") + 1).toLowerCase();
  if (app === "system") return PLATFORM.itself;
  if (app === "unknown") return "This program had closed before Sluice could tell which program it was, so there is nothing to limit.";
  if (needed(app)) return "This PC needs this program to get online or to let you sign in, so Sluice does not limit it.";
  if (app.startsWith("/") && NEVER_LINUX.includes(fileOf(app))) return "This is Sluice itself, so there is no limit to set.";
  if (exe === "svchost.exe") return "Windows needs the services that share this program, so Sluice does not limit it.";
  if (NEVER.includes(exe)) return "This is Sluice itself, so there is no limit to set.";
  return "Sluice can only limit programs on a drive of this PC.";
}

const programs = new Map<string, string>();

/**
 * What stays the same when an update moves a program into a folder with another version number: its
 * path with `*` for that number. The same as `version_key` in the service, which holds every version
 * of a program to one limit.
 */
export function programOf(path: string): string {
  let program = programs.get(path);
  if (program === undefined) {
    const separator = path.startsWith("/") ? "/" : "\\";
    const parts = path.split(separator);
    // The server of `\\server\share` may be an address, not a version. The file keeps its name.
    const server = path.startsWith("\\\\") ? 2 : -1;
    program = parts
      .map((part, i) => (i === parts.length - 1 || i === server ? part : part.split("_").map(withoutVersion).join("_")))
      .join(separator);
    programs.set(path, program);
  }
  return program;
}

/** A dotted number at the end becomes `*` when it stands alone or follows `-` or `v`. */
function withoutVersion(piece: string): string {
  // A build number may come after it, as in Defender's `4.18.24090.11-0`.
  const built = /^(.*\d)-\d+$/.exec(piece)?.[1];
  const text = built?.includes(".") ? built : piece;
  const [, name, number] = /^(.*?)([\d.]*)$/s.exec(text)!;
  return /^\d+(\.\d+)+$/.test(number) && /(^|[-v])$/.test(name) ? `${name}*` : text;
}

export function limitOf(reply: LimitsReply | null, app: string): LimitStatus | undefined {
  return reply?.rules.find((r) => r.app === app) ?? reply?.rules.find((r) => programOf(r.app) === programOf(app));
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

/** How many limits do what, or `null` with none. A limit that is off is not counted as one. */
export function limitsNote(reply: LimitsReply | null): string | null {
  const rules = reply?.rules ?? [];
  const blocked = rules.filter((r) => r.blocked && r.active).length;
  const capped = rules.filter((r) => r.up_bps !== null && r.cap_active && !(r.blocked && r.active)).length;
  const off = rules.filter(
    (r) => !r.waiting && ((r.blocked && !r.active) || (r.up_bps !== null && !r.cap_active)),
  ).length;
  const waiting = rules.filter((r) => r.waiting && !r.active && !r.cap_active).length;
  const parts = [
    blocked ? `${blocked} blocked` : "",
    capped ? `${capped} capped` : "",
    off ? `${off} not in effect` : "",
    waiting ? `${waiting} waiting` : "",
  ].filter(Boolean);
  return parts.join(", ") || null;
}

// As MIN_CAP_BPS and MAX_CAP_BPS in sluice-core. The service decides.
export const MIN_CAP = 8_000;
const MAX_CAP = 1_250_000_000;
/** The slider stops at 1 Gbps. The number field goes on to the highest cap. */
export const SLIDER_CAP = 125_000_000;
const SLIDER_STEPS = 1000;

/** A cap as it was set, where `formatRate` would round 1.25 Mbps to 1.3. */
export function capText(bps: number, unit: RateUnit): string {
  const units = unit === "bytes" ? ["B/s", "KB/s", "MB/s", "GB/s"] : ["bps", "Kbps", "Mbps", "Gbps"];
  let value = unit === "bytes" ? bps : bps * 8;
  let step = 0;
  while (value >= 1000 && step < units.length - 1) {
    value /= 1000;
    step += 1;
  }
  return `${Number(value.toFixed(3))} ${units[step]}`;
}

/** Bytes per second in one of the number field's units, Mbps or MB/s. */
export function fieldUnit(unit: RateUnit): number {
  return unit === "bytes" ? 1_000_000 : 125_000;
}

const NUMBER = /^(\d+(\.\d*)?|\.\d+)$/;

/** The cap typed into the number field, or `null` when it is not one. */
export function capFromField(text: string, unit: RateUnit): number | null {
  const typed = text.trim();
  if (!NUMBER.test(typed)) return null;
  const bps = Math.round(Number(typed) * fieldUnit(unit));
  return bps >= MIN_CAP && bps <= MAX_CAP ? bps : null;
}

/** Why the number field is not a cap, or `null` when it is one. */
export function capRefusal(text: string, unit: RateUnit): string | null {
  if (capFromField(text, unit) !== null) return null;
  const typed = text.trim();
  if (/^(\d+,\d*|,\d+)$/.test(typed)) return "Use a full stop for decimals and no commas, as in 2.5.";
  if (!NUMBER.test(typed)) return "Type a number.";
  return Number(typed) * fieldUnit(unit) < MIN_CAP
    ? `Too low. The lowest cap is ${capText(MIN_CAP, unit)}.`
    : `Too high. The highest cap is ${capText(MAX_CAP, unit)}.`;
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

const NO_DAEMON = PLATFORM.noDaemon;

const FAILED_WORDS = {
  set: { done: "The change", undone: "change the limits of" },
  block: { done: "Block", undone: "block" },
  unblock: { done: "Unblock", undone: "unblock" },
  cap: { done: "Cap", undone: "cap" },
  uncap: { done: "Removing the cap", undone: "remove the cap on" },
  schedule: { done: "Changing the times", undone: "set the times for" },
  quota: { done: "Changing the amount", undone: "set the amount for" },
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

const PROFILE_FAILED = {
  profile_save: "save",
  profile_apply: "switch to",
  profile_delete: "delete",
  profile_here: "set the network for",
  profile_away: "stop switching to",
} as const;

export type ProfileChange = keyof typeof PROFILE_FAILED;

/** The same for a saved set of limits. */
export function profileFailed(name: string, change: ProfileChange, result: Elevated): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return "The change was cancelled.";
    case "failed":
      return `Could not ${PROFILE_FAILED[change]} ${name} (code ${result.code}).`;
    case "no_daemon_exe":
      return NO_DAEMON;
  }
}

/** `sluice_core::MAX_PROFILES`. */
export const MAX_PROFILES = 20;

/** Why `name` cannot name a profile, as `sluice_core::profile_name_ok` judges it. */
export function profileNameRefusal(name: string): string | null {
  if (name === "") return "Give it a name.";
  return [...name].length > 40 || /["\\\p{Cc}]/u.test(name) ? "Use up to 40 characters, without quotes or backslashes." : null;
}

/** Under a profile's name. */
export function profileHelper(p: Profile, network: string | null | undefined): string {
  const apps = p.apps === 0 ? "No limits." : `Limits ${p.apps} ${p.apps === 1 ? "program" : "programs"}.`;
  if (p.network === null) return apps;
  return `${apps} Switches on when you join ${p.network}${p.network === network ? ", where you are now" : ""}.`;
}

/** The same for cutting everything off, or restoring it. */
export function lockdownFailed(on: boolean, result: Elevated): string | null {
  switch (result.result) {
    case "done":
      return null;
    case "cancelled":
      return "The change was cancelled.";
    case "failed":
      return `Could not ${on ? "cut off" : "restore"} the network (code ${result.code}).`;
    case "no_daemon_exe":
      return NO_DAEMON;
  }
}

/** What is known of a lockdown. `chosen` is `null` while the service cannot
 * say. `problem` is why blocks may have no effect. */
export interface LockdownView {
  chosen: boolean | null;
  rules: LockdownRules;
  problem: string | null;
}

/** What the banner says, or `null` while nothing is cut off or chosen to be. */
export function lockdownText({ chosen, rules, problem }: LockdownView): string | null {
  if (rules === "off") return chosen ? "You cut off the network, but it is not in effect." : null;
  if (rules === "partial") return "Part of your network access is cut off.";
  if (problem) {
    return chosen === false
      ? "The network may still be cut off."
      : "You cut off the network, but it may not be in effect.";
  }
  return chosen === false ? "The network is still cut off." : "All network access is cut off.";
}

/** Under the switch that blocks new programs. `from` is when it starts, during
 * the first day after installing. */
export function blockNewHelper(from: number | null | undefined, now = new Date()): string {
  const what =
    `A program that goes online for the first time is blocked within a minute, until you unblock it here or in the log. Programs that ${PLATFORM.notNew} are not blocked. An update installed in a new folder can count as new.`;
  if (!from) return what;
  return `${what} Starts ${alertWhen(from, now)}. Programs seen before then are allowed.`;
}

/** What to say when a block was accepted and is still not in effect. */
export function blockDidNothing(reply: LimitsReply | null, app: string): string | null {
  const rule = limitOf(reply, app);
  if (!rule || rule.active || rule.waiting) return null;
  return reply?.problem ?? "Block is not in effect.";
}

/** The same for a cap. */
export function capDidNothing(reply: LimitsReply | null, app: string): string | null {
  const rule = limitOf(reply, app);
  if (!rule || rule.up_bps === null || rule.cap_active || rule.waiting) return null;
  return reply?.cap_problem ?? "Cap is not in effect.";
}

export const BLOCK_HINT = PLATFORM.blockHint;
export const STOPPED_NOTE = "Blocked and capped apps stay limited while the service is stopped.";

/** A setting in a word, for where there is no room for more. `null` until it is known. */
export const onOff = (on: boolean | undefined) => (on === undefined ? null : on ? "On" : "Off");

export function promptHelper(on: boolean): string {
  return on
    ? PLATFORM.prompt
    : "Any program you run can change blocks and caps.";
}
