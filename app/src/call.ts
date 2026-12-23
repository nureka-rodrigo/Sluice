// How the popup next to the clock asks the window for the page of an app. The window may have to be
// built first, so the call lies in the storage that both share until somebody answers it.
// No Solid, DOM or Tauri imports, so Node can run the tests.

export const CALL_KEY = "sluice.call";
/** Long enough for a window to be built. An older call is about something the user has forgotten. */
export const CALL_KEEPS_MS = 15_000;

export interface Called {
  app: string;
  name: string;
}

export function writeCall({ app, name }: Called, now: number): string {
  return JSON.stringify({ app, name, at: now });
}

/** Whose page was asked for, unless nobody did or it was too long ago. */
export function parseCall(raw: string | null, now: number): Called | null {
  let v: Partial<Called & { at: number }> | null;
  try {
    v = JSON.parse(raw ?? "null");
  } catch {
    return null;
  }
  if (typeof v?.app !== "string" || v.app === "" || typeof v.name !== "string" || typeof v.at !== "number") return null;
  const age = now - v.at;
  return age >= 0 && age <= CALL_KEEPS_MS ? { app: v.app, name: v.name } : null;
}
