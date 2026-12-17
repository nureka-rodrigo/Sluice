// Search filter for the app lists. Type-only imports, so Node's type
// stripping can run the tests without a bundler.
import type { AppStat } from "./types";

/**
 * Apps whose name or executable path contains `query`, ignoring case and
 * surrounding spaces. A blank query returns `apps` itself.
 */
export function filterApps(apps: AppStat[], query: string): AppStat[] {
  const q = query.trim().toLowerCase();
  if (q === "") return apps;
  return apps.filter((a) => a.name.toLowerCase().includes(q) || a.app.toLowerCase().includes(q));
}
