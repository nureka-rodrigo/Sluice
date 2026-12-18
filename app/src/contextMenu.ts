// The webview's built-in right-click menu (Refresh, Save as, Print, Inspect) means nothing
// in a desktop app, so it is hidden. Text fields keep theirs: Cut, Copy and Paste are useful there.

/** What the check needs from an element; a DOM element satisfies it. */
export interface MenuTarget {
  tagName?: string;
  type?: string;
  isContentEditable?: boolean;
}

// Input types that take typed text. A checkbox or button has nothing to paste into.
const TEXT_INPUTS = new Set(["", "text", "search", "email", "url", "tel", "password", "number"]);

/** True when the webview's own context menu should be allowed for a right-click on `target`. */
export function keepsNativeMenu(target: MenuTarget | null): boolean {
  if (target === null) return false;
  if (target.isContentEditable === true) return true;
  const tag = target.tagName?.toUpperCase();
  if (tag === "TEXTAREA") return true;
  return tag === "INPUT" && TEXT_INPUTS.has((target.type ?? "").toLowerCase());
}
