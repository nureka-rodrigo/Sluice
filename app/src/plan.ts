// The words and numbers of the data plan. No Tauri here, so tests can load it.
import { formatBytes } from "./format.ts";
import type { PlanStatus } from "./types";

const GB = 1_000_000_000;

/** The stored allowance as it is typed, in GB. */
export function allowanceText(bytes: number): string {
  return String(Number((bytes / GB).toFixed(3)));
}

/** Bytes for what was typed in GB, or `null` when it is not an allowance. The app's Rust side checks the same range. */
export function parseAllowance(text: string): number | null {
  const gb = Number(text.trim());
  // A blank field is 0, and so below the range.
  return gb >= 0.1 && gb <= 1_000_000 ? Math.round(gb * GB) : null;
}

/** A local date as "Dec 5". */
function day(unixS: number): string {
  return new Date(unixS * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

export function planNote(s: PlanStatus): string {
  return `↓ ${formatBytes(s.down)} · ↑ ${formatBytes(s.up)} · since ${day(s.start)}`;
}

export function planOutlook(s: PlanStatus): string {
  const used = s.up + s.down;
  const allowance = formatBytes(s.allowance);
  if (used >= s.allowance) return `Your ${allowance} internet plan is used up.`;
  const share = `${Math.floor((used * 100) / s.allowance)}% of your ${allowance} internet plan.`;
  return s.runs_out === null ? share : `${share} At this rate it runs out on ${day(s.runs_out)}.`;
}
