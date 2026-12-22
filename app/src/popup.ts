// What the tray popup says. No Solid or Tauri imports, so Node's type stripping
// can run the tests.
import type { AppStat, DaemonStatus } from "./types";

/** The rates of every app together, in bytes per second. */
export function popupTotals(apps: AppStat[]): { down: number; up: number } {
  let down = 0;
  let up = 0;
  for (const a of apps) {
    down += a.rate.down_bps;
    up += a.rate.up_bps;
  }
  return { down, up };
}

/** Why there are no rates. The same words as the tray tooltip. */
export function popupWords(status: DaemonStatus): string {
  return status.state === "version_mismatch" ? "Service needs an update" : "Service not running";
}
