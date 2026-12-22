// Asking GitHub whether a newer Sluice exists. No Solid or Tauri imports, so
// Node's type stripping can run the tests without a bundler.

/**
 * The release list, not `/releases/latest`: that skips pre-releases, and every
 * release so far is one.
 */
export const RELEASES_URL = "https://api.github.com/repos/nureka-rodrigo/Sluice/releases?per_page=20";

/** How long one check may take. */
const TIMEOUT_MS = 10_000;

export type UpdateResult = { state: "current" } | { state: "available"; version: string } | { state: "failed" };

export type UpdateCheck = { state: "checking" } | UpdateResult;

export type Fetch = (url: string, init: RequestInit) => Promise<Response>;

/** `0.1.2` or `v0.1.2` as three numbers, or `null` for anything else. */
function parseVersion(text: unknown): number[] | null {
  const m = typeof text === "string" ? /^v?(\d+)\.(\d+)\.(\d+)$/.exec(text) : null;
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

function compare(a: number[], b: number[]): number {
  return a[0] - b[0] || a[1] - b[1] || a[2] - b[2];
}

/** The highest version in GitHub's release list, without the `v`. Drafts do not count. */
export function latestVersion(releases: unknown): string | null {
  if (!Array.isArray(releases)) return null;
  let best: number[] | null = null;
  for (const r of releases) {
    if (!r || r.draft === true) continue;
    const v = parseVersion(r.tag_name);
    if (v && (!best || compare(v, best) > 0)) best = v;
  }
  return best ? best.join(".") : null;
}

/** One request to GitHub. It never rejects: every problem is `failed`. */
export async function checkForUpdate(current: string, fetchFn: Fetch, timeoutMs = TIMEOUT_MS): Promise<UpdateResult> {
  const have = parseVersion(current);
  if (!have) return { state: "failed" };
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeoutMs);
  try {
    const response = await fetchFn(RELEASES_URL, {
      headers: { Accept: "application/vnd.github+json" },
      cache: "no-store",
      credentials: "omit",
      referrerPolicy: "no-referrer",
      signal: abort.signal,
    });
    if (!response.ok) return { state: "failed" };
    const latest = latestVersion(await response.json());
    if (!latest) return { state: "failed" };
    return compare(parseVersion(latest)!, have) > 0 ? { state: "available", version: latest } : { state: "current" };
  } catch {
    return { state: "failed" };
  } finally {
    clearTimeout(timer);
  }
}

/** The line under the version on the Settings screen. */
export function updateText(check: UpdateCheck | null): string {
  switch (check?.state) {
    case "checking":
      return "Checking.";
    case "current":
      return "You have the latest version.";
    case "available":
      return `Sluice ${check.version} is available.`;
    case "failed":
      return "Could not check for updates.";
    default:
      return "";
  }
}

/** `run`, but a call while one is in progress gets that one's promise. */
export function oneAtATime<T>(run: () => Promise<T>): () => Promise<T> {
  let running: Promise<T> | null = null;
  return () => {
    running ??= run().finally(() => (running = null));
    return running;
  };
}

export const AUTO_CHECK_KEY = "sluice.updateAutoCheck";

export interface AutoCheckStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

/** Off unless it was switched on here. Missing or blocked storage means off. */
export function readAutoCheck(storage: AutoCheckStorage | undefined): boolean {
  try {
    return storage?.getItem(AUTO_CHECK_KEY) === "on";
  } catch {
    return false;
  }
}

/** Remember the switch. Blocked storage is ignored: the choice then lasts until the app closes. */
export function saveAutoCheck(storage: AutoCheckStorage | undefined, on: boolean): void {
  try {
    storage?.setItem(AUTO_CHECK_KEY, on ? "on" : "off");
  } catch {
    // The switch still applies for this session.
  }
}
