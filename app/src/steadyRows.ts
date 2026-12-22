// App rows that keep still while they are being pointed at. The lists are
// sorted busiest first, so without this a Block switch could move away just as
// it is clicked.
import { createMemo, createSignal, type JSX } from "solid-js";
import { holdOrder } from "./live.ts";
import type { AppStat } from "./types";

/**
 * `apps()`, held in place while the pointer or keyboard focus is in the element
 * that `handlers` are spread on. A new `query()` lets go.
 */
export function createSteadyRows(apps: () => AppStat[], query: () => string) {
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);
  let lastQuery = query();
  const rows = createMemo<AppStat[]>((shown) => {
    const latest = apps();
    const q = query();
    const held = (pointed() || focused()) && q === lastQuery;
    lastQuery = q;
    return held && shown.length > 0 ? holdOrder(shown, latest) : latest;
  }, []);
  const handlers: JSX.HTMLAttributes<HTMLTableSectionElement> = {
    onPointerEnter: () => setPointed(true),
    onPointerLeave: () => setPointed(false),
    // Keyboard focus only: a click also focuses, and must not hold for good.
    onFocusIn: (e) => setFocused(e.target.matches(":focus-visible")),
    onFocusOut: (e) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocused(false);
    },
  };
  return { rows, handlers };
}
