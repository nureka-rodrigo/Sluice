// The words of an alert. No Tauri here, so tests can load it.
import { formatBytes, formatClock } from "./format.ts";
import type { Alert } from "./types";

export function alertTitle(a: Alert): string {
  return a.kind === "new_app" ? "New app online" : "Unusual upload";
}

export function alertText(a: Alert): string {
  return a.kind === "new_app"
    ? `${a.name} used the internet for the first time.`
    : `${a.name} uploaded ${formatBytes(a.bytes)} in 10 minutes.`;
}

/** "14:05" today, "Dec 5, 14:05" before. */
export function alertWhen(atS: number, now = new Date()): string {
  const at = new Date(atS * 1000);
  const clock = formatClock(at.getTime());
  if (at.toDateString() === now.toDateString()) return clock;
  return `${at.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${clock}`;
}

/** The file name of a silenced program, which is a path with its version folders starred. */
export function mutedName(program: string): string {
  return program.slice(program.lastIndexOf("\\") + 1);
}
