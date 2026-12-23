// What Find narrows the lists of apps by. No Solid, DOM or Tauri imports, so Node can run the tests.

/**
 * Apps whose name or executable path contains `query`, ignoring case and
 * surrounding spaces. A blank query returns `apps` itself.
 */
export function filterApps<T extends { app: string; name: string }>(apps: T[], query: string): T[] {
  const q = query.trim().toLowerCase();
  if (q === "") return apps;
  return apps.filter((a) => a.name.toLowerCase().includes(q) || a.app.toLowerCase().includes(q));
}
