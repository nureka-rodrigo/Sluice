// What History shows. It stays as it was while other screens are open.
import { batch, createSignal } from "solid-js";
import { trafficQuery, windowQuery, type RangeId } from "./historyData";
import type { List } from "./historyRows";
import type { Selection } from "./scrubberData";
import { toggleChip, type Chip } from "./trafficData";
import type { TrafficFilter, TrafficQuery } from "./types";

export const [range, setRange] = createSignal<RangeId>("1h");
/** The part of the range that was picked, or `null` for all of it. */
export const [part, setPart] = createSignal<Selection | null>(null);
export const [chips, setChips] = createSignal<Chip[]>([]);
/** What the rows are. */
export const [list, setList] = createSignal<List>("apps");

export const toggle = (chip: Chip) => setChips((all) => toggleChip(all, chip));

/** Another range. A part of the last one means nothing in it. */
export function showRange(id: RangeId, of: Selection | null = null): void {
  batch(() => {
    setRange(id);
    setPart(of);
  });
}

/** Opened from elsewhere: a time, and nothing but `only` in it. */
export function showTime(id: RangeId, of: Selection | null, only: Chip[] = []): void {
  batch(() => {
    showRange(id, of);
    setChips(only);
  });
}

/** Ranges of whole days, where the time of day means nothing. */
export const byDay = (id: RangeId) => id === "30d" || id === "1y";

/** The time on show, as a request to the service. */
export function timeQuery(id: RangeId, of: Selection | null, now: Date, filter: TrafficFilter): TrafficQuery {
  return of === null ? trafficQuery(id, now, filter) : windowQuery(of.from, of.to, now, filter);
}
