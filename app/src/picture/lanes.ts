// Which apps the picture shows, in what order and in which shade. The order follows the traffic of
// the whole visible time, and changes seldom, so that an app can be found where it was.
// No Solid, DOM or Tauri imports, so Node can run the tests.

export type Shade = 0 | 1 | 2;

export interface Lane {
  app: string;
  name: string;
  shade: Shade;
}

export interface Lanes {
  list: Lane[];
  /** When the order last changed by itself, on the same clock as `Bounds.now`. */
  swapped: number;
  /** What each app moved in the visible time. For a blocked one, before it was blocked. */
  weights: ReadonlyMap<string, number>;
  /** The last shade of every app seen, for when it comes back. */
  shades: ReadonlyMap<string, Shade>;
}

/** An app that asks for a lane. */
export interface Claim {
  app: string;
  name: string;
  /** Bytes in the visible time. */
  weight: number;
  /** Blocked, so it has no traffic to show for itself. */
  shut: boolean;
  /** The user picked it out, so it has a lane whatever it moved. */
  must?: boolean;
}

export const NO_LANES: Lanes = { list: [], swapped: -Infinity, weights: new Map(), shades: new Map() };

/** At most one change of place in this many seconds. */
export const SWAP_EVERY_S = 10;
/** How much more traffic it takes to pass another app. */
const LEAD = 1.25;

export interface Bounds {
  /** How many lanes fit. */
  room: number;
  /** Seconds, on a clock that nobody sets. */
  now: number;
  /** The user is at the bank: nothing there may move. */
  hold: boolean;
  /** Sort everything anew, as when the first minutes have just arrived. */
  fresh: boolean;
}

export function arrange(lanes: Lanes, claims: Claim[], { room, now, hold, fresh }: Bounds): Lanes {
  const asking = new Map(claims.filter((c) => c.weight > 0 || c.shut || c.must).map((c) => [c.app, c]));
  const weights = new Map(
    claims.map((c) => [c.app, c.shut ? Math.max(c.weight, lanes.weights.get(c.app) ?? 0) : c.weight]),
  );
  const weight = (app: string) => weights.get(app) ?? 0;

  let swapped = fresh ? now : lanes.swapped;
  let list = fresh ? [] : lanes.list.filter((l) => hold || asking.has(l.app));
  /** The one to go first. Those that were picked out stay as long as there are others. */
  const weakest = () => {
    const free = list.filter((l) => !asking.get(l.app)?.must);
    return (free.length > 0 ? free : list).reduce((w, l) => (weight(l.app) <= weight(w.app) ? l : w));
  };
  while (list.length > room) {
    const out = weakest();
    list = list.filter((l) => l !== out);
  }

  const heavier = (a: Claim, b: Claim) => weight(b.app) - weight(a.app);
  let waiting = [...asking.values()].filter((c) => !list.some((l) => l.app === c.app)).sort(heavier);
  const musts = waiting.filter((c) => c.must).slice(0, room);
  if (musts.length > 0) {
    while (list.length + musts.length > room) {
      const out = weakest();
      list = list.filter((l) => l !== out);
    }
    const others = waiting.filter((c) => !musts.includes(c));
    const free = room - list.length - musts.length;
    waiting = [...[...musts, ...others.slice(0, free)].sort(heavier), ...others.slice(free)];
  }
  const moved = new Set<string>();
  const join = (c: Claim) => {
    moved.add(c.app);
    const above = list[list.length - 1]?.shade;
    const own = lanes.shades.get(c.app) ?? ((list.length % 3) as Shade);
    list = [...list, { app: c.app, name: c.name, shade: own === above ? free(above) : own }];
  };
  while (list.length < room && waiting.length > 0) join(waiting.shift()!);

  if (!hold && now - swapped >= SWAP_EVERY_S) {
    const next = waiting[0];
    const out = next && list.length > 0 ? weakest() : null;
    if (next && out && weight(next.app) > LEAD * weight(out.app)) {
      list = list.filter((l) => l !== out);
      join(next);
      swapped = now;
    } else {
      const lead = (i: number) => weight(list[i + 1].app) / Math.max(1, weight(list[i].app));
      let best = -1;
      for (let i = 0; i + 1 < list.length; i++) if (lead(i) > LEAD && (best < 0 || lead(i) > lead(best))) best = i;
      if (best >= 0) {
        const up = list[best + 1];
        moved.add(up.app);
        list = list.with(best + 1, list[best]).with(best, up);
        swapped = now;
      }
    }
  }

  list = apart(list, moved);
  // Names can change, as when an update moves in.
  list = list.map((l) => {
    const name = asking.get(l.app)?.name ?? l.name;
    return name === l.name ? l : { ...l, name };
  });
  const same = list.length === lanes.list.length && list.every((l, i) => l === lanes.list[i]);
  const shades = same ? lanes.shades : new Map([...lanes.shades, ...list.map((l) => [l.app, l.shade] as const)]);
  return { list: same ? lanes.list : list, swapped, weights, shades };
}

/** A shade that none of these neighbours has. */
function free(...taken: (Shade | undefined)[]): Shade {
  return ([0, 1, 2] as Shade[]).find((s) => !taken.includes(s))!;
}

/** Makes neighbours differ, by changing the one that moved, or else the lower one. */
function apart(list: Lane[], moved: Set<string>): Lane[] {
  let out = list;
  for (let i = 1; i < out.length; i++) {
    if (out[i].shade !== out[i - 1].shade) continue;
    const at = moved.has(out[i - 1].app) && !moved.has(out[i].app) ? i - 1 : i;
    out = out.with(at, { ...out[at], shade: free(out[at - 1]?.shade, out[at + 1]?.shade) });
  }
  return out;
}
