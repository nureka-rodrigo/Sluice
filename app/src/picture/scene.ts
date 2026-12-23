// What a picture shows: a stretch of time and what moved in it. A live one follows the clock and
// speaks of speeds. One of the past stands still and speaks of amounts, as the lists beside it do.
// No Solid, DOM or Tauri imports, so Node can run the tests.
import { formatClockSeconds } from "../live.ts";
import type { Pair } from "../scrubberData.ts";
import type { ByteTotals } from "../types";
import { readPast, type Past, type Step } from "./past.ts";
import { moment, type Moment, type Water } from "./streams.ts";
import { eachText, stepText, timeMarks, type Mark } from "./times.ts";

export interface Scene {
  /** Names it. The same one only moves on, another one is a new picture. */
  key: string;
  water: Water;
  /** The time on show, or `null` when it runs with the clock. */
  fixed: Pair | null;
  /** Seconds on show. */
  span: number;
  unit: "speed" | "amount";
  /** What an amount is for, as "per minute". */
  each: string;
  /** Seconds between two readings. */
  step: number;
  /** The share of its width over which it fades out on the left. */
  veil: number;
  /** What fills a river at the least, in bytes per second or per step. */
  floor: number;
  marks: (from: number, to: number) => Mark[];
  read: (t: number) => Moment | null;
  /** Where the line stands that marks a reading. */
  snap: (t: number) => number;
  when: (m: Moment) => string;
  /** What a bar shows of a row. */
  bars: (row: string) => { down: number; up: number };
}

/** Quieter traffic than 1 Mbps is not blown up to fill the river. */
const LEAST_SPEED = 125_000;
const LEAST_AMOUNT = 1_000_000;
const NOTHING = { down: 0, up: 0 };

/** The last `span` seconds, up to now. */
export function liveScene(water: Water, span: number): Scene {
  const [every, unit, name] = span <= 120 ? [15, 1, "s"] : [60, 60, "min"];
  const newest = water.at.length - 1;
  return {
    key: `live ${span}`,
    water,
    fixed: null,
    span,
    unit: "speed",
    each: "",
    step: 1,
    veil: 0.16,
    floor: LEAST_SPEED,
    marks: (from, to) => {
      const marks: Mark[] = [];
      for (let s = 0; to - s > from; s += every) marks.push({ t: to - s, text: s === 0 ? "now" : `${s / unit} ${name} ago` });
      return marks;
    },
    read: (t) => moment(water, t),
    snap: (t) => t,
    when: (m) => formatClockSeconds(m.at),
    bars: (row) => {
      const s = water.streams.find((q) => q.app === row);
      return s && newest >= 0 ? { down: s.down[newest], up: s.up[newest] } : NOTHING;
    },
  };
}

/** A stretch of the last minutes, second by second. It runs up to now when it has no end. */
export function secondsScene(water: Water, from: number, until: number | null): Scene {
  const to = until ?? water.at[water.at.length - 1] ?? from;
  // A second more on both sides, for the line to come from and to go to.
  const first = Math.max(0, water.at.findIndex((t) => t > from) - 1);
  const past = water.at.findIndex((t) => t >= to);
  const end = past < 0 ? water.at.length : past + 1;
  const part: Water = {
    at: water.at.slice(first, end),
    streams: water.streams.map((s) => ({ ...s, down: s.down.slice(first, end), up: s.up.slice(first, end) })),
  };
  return {
    ...liveScene(part, to - from),
    // The same picture for as long as it runs, or it would come up anew every second.
    key: `seconds ${from} ${until ?? "now"}`,
    fixed: { from, to },
    veil: 0,
    marks: timeMarks,
  };
}

/** What the service kept. `rows` is what each row beside it came to in all of that time. */
export function pastScene(key: string, past: Past, rows: ReadonlyMap<string, ByteTotals>, now: Date): Scene {
  const middle = (s: Step) => (s.at + s.until) / 2;
  return {
    key,
    water: past.water,
    fixed: { from: past.from, to: past.to },
    span: past.to - past.from,
    unit: "amount",
    each: eachText(past.step),
    step: past.step,
    // Only where nobody measured before.
    veil: past.water.at.length > 0 && past.water.at[0] > past.from ? 0.02 : 0,
    floor: LEAST_AMOUNT,
    marks: timeMarks,
    read: (t) => readPast(past, t),
    snap: (t) => {
      const step = readPast(past, t);
      return step === null ? t : middle(step);
    },
    when: (m) => stepText(m.at, (m as Step).until, now),
    bars: (row) => rows.get(row) ?? NOTHING,
  };
}
