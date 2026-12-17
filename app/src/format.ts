const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB"];
const BIT_UNITS = ["bps", "Kbps", "Mbps", "Gbps", "Tbps"];

/** Scale by 1000 into the largest fitting unit; same rule as `top.rs`. */
function scale(value: number, units: string[]): string {
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toFixed(digits)} ${units[unit]}`;
}

/** Human-readable byte count, base 1000 to match ISP plans. */
export function formatBytes(bytes: number): string {
  return scale(bytes, BYTE_UNITS);
}

/** Rate in bits per second, from a byte rate. */
export function formatRate(bytesPerSec: number): string {
  return scale(bytesPerSec * 8, BIT_UNITS);
}

/** Local time of day, 24-hour `HH:MM`. */
export function formatClock(unixMs: number): string {
  const d = new Date(unixMs);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** Percentage with one decimal. */
export function formatPct(pct: number): string {
  return `${pct.toFixed(1)}%`;
}
