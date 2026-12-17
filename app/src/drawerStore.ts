// Whether the sidebar is collapsed, as a Solid signal over drawerStorage.
import { createSignal } from "solid-js";
import { readCollapsed, saveCollapsed } from "./drawerStorage.ts";

const [isCollapsed, setIsCollapsed] = createSignal(readCollapsed());

export { DRAWER_KEY } from "./drawerStorage.ts";
export const collapsed = isCollapsed;

/** Collapse or expand the sidebar and remember the choice. */
export function setCollapsed(next: boolean): void {
  setIsCollapsed(next);
  saveCollapsed(next);
}
