// The colour family of the service state chip. No Solid imports, so Node can test it.
import type { ServiceState } from "./types";

/** positive: recording. warning: not recording. progress: Windows is changing it. neutral: not known. */
export type ServiceTone = "positive" | "warning" | "progress" | "neutral";

export function serviceTone(state: ServiceState | null): ServiceTone {
  switch (state) {
    case "running":
      return "positive";
    case "stopped":
    case "not_installed":
      return "warning";
    case "starting":
    case "stopping":
      return "progress";
    default:
      return "neutral";
  }
}
