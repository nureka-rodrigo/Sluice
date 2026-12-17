// The saved state of the sidebar. No Solid here, so Node can test it.

export const DRAWER_KEY = "sluice.drawer";

/** The saved choice; a missing, unknown or unreadable value means expanded. */
export function readCollapsed(): boolean {
  try {
    return window.localStorage.getItem(DRAWER_KEY) === "collapsed";
  } catch {
    return false;
  }
}

/** Remembers the choice; blocked or full storage is ignored, so it lasts until the app closes. */
export function saveCollapsed(collapsed: boolean): void {
  try {
    window.localStorage.setItem(DRAWER_KEY, collapsed ? "collapsed" : "expanded");
  } catch {
    // Nothing to do: the choice still applies to this session.
  }
}
