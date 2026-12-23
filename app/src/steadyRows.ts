// App rows that keep still while they are being pointed at. The lists are
// sorted busiest first, so without this a Block switch could move away just as
// it is clicked.
import { createMemo } from "solid-js";
import { createAttention } from "./attention.ts";
import { holdOrder } from "./live.ts";
import type { AppStat } from "./types";

/**
 * `apps()`, held in place while the pointer or keyboard focus is in the element
 * that `handlers` are spread on. A new `query()` lets go.
 */
export function createSteadyRows(apps: () => AppStat[], query: () => string) {
  const { there, handlers } = createAttention<HTMLTableSectionElement>();
  let lastQuery = query();
  const rows = createMemo<AppStat[]>((shown) => {
    const latest = apps();
    const q = query();
    const held = there() && q === lastQuery;
    lastQuery = q;
    return held && shown.length > 0 ? holdOrder(shown, latest) : latest;
  }, []);
  return { rows, handlers };
}
