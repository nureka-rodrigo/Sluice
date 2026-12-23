// What the service kept of the past, as water the pictures can draw. Its thickness is what moved in
// each step of time, a minute or a day, so that a picture and the lists beside it speak of the same
// bytes. No Solid, DOM or Tauri imports, so Node can run the tests.
import { plainName } from "../names.ts";
import { windowBucket, type Selection } from "../scrubberData.ts";
import type { TrafficReply } from "../types";
import type { Moment, Water } from "./streams.ts";
import { midnightNear } from "./times.ts";

const DAY = 86_400;
const WEEK = 7 * DAY;
/** The first Monday, in days since 1970. */
const MONDAY = 4;
/** More steps than this run into each other. */
const MOST_STEPS = 180;
/** A step that has only begun is drawn as if this much of it had gone on like the one before. */
const LEAD = 1 / 4;
/** Without one before, its pace says something after so many seconds. */
const PACE_FROM_S = 10;

/** What moved in one step, in bytes. */
export interface Step extends Moment {
  until: number;
}

export interface Past {
  /** Bytes a step. One that is still filling is as thick as it will be if it goes on like this. */
  water: Water;
  /** The time on show, in unix seconds. */
  from: number;
  to: number;
  /** Seconds in a whole step. */
  step: number;
  /** All of that time, oldest first. */
  steps: Step[];
}

/** The step to draw `span` seconds in, when `bucket` is the finest there is. */
export function stepFor(span: number, bucket: number): number {
  const step = Math.max(bucket, windowBucket(span));
  return span / step > MOST_STEPS ? WEEK : step;
}

interface Asked {
  now: number;
  /** Local time minus UTC, in seconds. */
  offset: number;
  /** No filter is on, so a start without any traffic is time from before Sluice was there. */
  whole: boolean;
  step?: number;
}

export function pastOf(reply: Pick<TrafficReply, "bucket_secs" | "buckets" | "streams">, { now, offset, whole, step: wanted }: Asked): Past | null {
  const { bucket_secs: bucket, buckets, streams } = reply;
  if (buckets.length === 0) return null;
  /** Where a bucket ends. A day may be an hour longer or shorter than the others. */
  const endOf = (i: number) => buckets[i + 1]?.start ?? (bucket >= DAY ? midnightNear : Number)(buckets[i].start + bucket);
  const from = buckets[0].start;
  const to = endOf(buckets.length - 1);
  const step = wanted ?? stepFor(to - from, bucket);

  // The buckets of each step. Steps begin at round local times, weeks on Monday. A day is told by its
  // noon, which is on that day in summer and winter time alike.
  const shift = offset - (step === WEEK ? MONDAY * DAY : 0) + (bucket >= DAY ? DAY / 2 : 0);
  const groups: { first: number; last: number }[] = [];
  let at = Number.NaN;
  buckets.forEach((b, i) => {
    const n = Math.floor((b.start + shift) / step);
    if (n === at) groups[groups.length - 1].last = i;
    else groups.push({ first: i, last: i });
    at = n;
  });

  const sum = (values: number[], { first, last }: { first: number; last: number }) => {
    let all = 0;
    for (let i = first; i <= last; i++) all += values[i];
    return all;
  };
  // A day counts as a whole one from its first minute: what it will come to by the evening is a guess.
  const gone = buckets.map((b) => (bucket >= DAY ? bucket : Math.min(bucket, Math.max(0, now - b.start))));
  const passed = groups.map((g) => sum(gone, g));
  const begun = groups.length - 1;
  const ends = Math.floor((buckets[groups[begun].first].start + shift) / step) * step + step - shift;
  const lead = bucket < DAY && now < ends ? LEAD * step * (1 - passed[begun] / step) : 0;

  const steps = groups.map<Step>((g) => {
    const apps = streams
      .map((s) => ({ app: s.app, name: plainName(s.app, s.name), down: sum(s.down, g), up: sum(s.up, g) }))
      .filter((a) => a.down + a.up > 0)
      .sort((a, b) => b.down + b.up - (a.down + a.up));
    let [down, up] = [0, 0];
    for (let i = g.first; i <= g.last; i++) [down, up] = [down + buckets[i].down, up + buckets[i].up];
    return { at: buckets[g.first].start, until: endOf(g.last), down, up, apps };
  });

  const start = whole ? steps.findIndex((s) => s.down + s.up > 0) : 0;
  const known = start < 0 ? [] : steps.slice(start);
  /** In the middle of its step, and out to both ends. */
  const spread = <T>(first: T, middle: T[], last: T) => (known.length > 0 ? [first, ...middle, last] : []);
  const row = (values: number[]) => {
    const drawn: number[] = [];
    for (let i = groups.length - known.length; i < groups.length; i++) {
      const before = drawn[drawn.length - 1];
      const bytes = sum(values, groups[i]);
      // What has not come yet goes on like what there is.
      if (passed[i] === 0 && (i < begun || lead === 0)) drawn.push(before ?? 0);
      else if (i < begun || lead === 0) drawn.push((bytes * step) / passed[i]);
      else if (before === undefined) drawn.push((bytes * step) / Math.max(PACE_FROM_S, passed[i]));
      else drawn.push((bytes * step + before * lead) / (passed[i] + lead));
    }
    return spread(drawn[0], drawn, drawn[drawn.length - 1]);
  };
  return {
    water: {
      at: spread(known[0]?.at, known.map((s) => (s.at + s.until) / 2), to),
      streams: known.length > 0 ? streams.map((s) => ({ app: s.app, name: s.name, down: row(s.down), up: row(s.up) })) : [],
    },
    from,
    to,
    step,
    steps,
  };
}

/** The step a time is in, or `null` when it is not on show. */
export function readPast(past: Past, t: number): Step | null {
  if (t === past.to) return past.steps[past.steps.length - 1];
  return past.steps.find((s) => t >= s.at && t < s.until) ?? null;
}

/**
 * What a click at `t` picks: its step with the one on each side, or a day alone. While that is still
 * filling it runs up to now. `null` when there is nothing there, or nothing else.
 */
export function around(past: Past, t: number, now: number): Selection | null {
  const { steps } = past;
  const hit = readPast(past, t);
  if (hit === null) return null;
  const i = steps.indexOf(hit);
  const beside = past.step >= DAY ? 0 : 1;
  const from = steps[Math.max(0, i - beside)].at;
  const to = steps[Math.min(steps.length - 1, i + beside)].until;
  return from <= past.from && to >= past.to ? null : { from, to: to >= now ? null : to };
}
