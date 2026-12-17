// Whether the sidebar is collapsed, as a Solid signal saved in localStorage.
import { createSignal } from "solid-js";

export const DRAWER_KEY = "sluice.drawer";

type Saved = "collapsed" | "expanded";

/** The saved choice; a missing, unknown or unreadable value means expanded. */
export function readCollapsed(): boolean {
  try {
    return window.localStorage.getItem(DRAWER_KEY) === ("collapsed" satisfies Saved);
  } catch {
    return false;
  }
}

function save(isCollapsed: boolean) {
  try {
    window.localStorage.setItem(DRAWER_KEY, isCollapsed ? "collapsed" : "expanded");
  } catch {
    // Storage is blocked or full: the choice lasts until the app closes.
  }
}

const [isCollapsed, setIsCollapsed] = createSignal(readCollapsed());

export const collapsed = isCollapsed;

/** Collapse or expand the sidebar and remember the choice. */
export function setCollapsed(next: boolean): void {
  setIsCollapsed(next);
  save(next);
}
