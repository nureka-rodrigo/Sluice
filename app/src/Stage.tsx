// The picture with the rows beside it, which Now and History are made of. The water ends at a wall,
// and every row that is an app has a gate in it.
import { createEffect, createMemo, createSignal, createUniqueId, For, onCleanup, onMount, Show, Suspense, type JSX } from "solid-js";
import AppIcon from "./AppIcon";
import { createAttention } from "./attention";
import { alongRows } from "./focus";
import Gate from "./Gate";
import { SHUT } from "./gateRules";
import { cutOff, dragged, gateFor, limitNow } from "./gateStore";
import type { Picture as Kind } from "./look/look";
import { changeLook, shown } from "./look/lookStore";
import { arrange, NO_LANES, type Claim, type Lanes, type Shade } from "./picture/lanes";
import type { GateAt } from "./picture/paint";
import Picture from "./picture/Picture";
import { layRows, MOST_LANES, rowMiddle } from "./picture/rows";
import type { Scene } from "./picture/scene";
import { keepPlaces } from "./picture/table";
import { covered, iconsOnly, opened, setListed } from "./place";

/** Gates fall one after another when everything is cut off. */
const FALL_MS = 55;

/** Whether every row is on show, with its numbers in columns where the picture would be. */
export const table = () => shown().picture === "table";

/** Whether the names beside the wall are out of sight, so that the picture has to say them. */
const named = () => iconsOnly() || covered();

/** A row's place on the stage. */
export interface Spot {
  /** An app, or what else the rows are. */
  key: string;
  name: () => string;
  i: () => number;
  /** Everything is cut off, and its gate has fallen. */
  cut: () => boolean;
  /** Its stream or bar is pointed at. */
  pointed: () => boolean;
  /** It is pointed at itself, and has no room for its words. */
  told: () => boolean;
  point: (on: boolean) => void;
}

/** What a map on the stage shares with the rows beside it. */
export interface MapAt {
  /** The row that is pointed at, or whose page is open. */
  only: () => string | null;
  point: (key: string | null) => void;
}

interface Props {
  scene: Scene;
  /** Draws the world map. */
  map?: (at: MapAt) => JSX.Element;
  /** What the rows are, as "Apps". */
  label: string;
  /** Only apps have gates. */
  gates: boolean;
  /** All that ask for a row. */
  claims: Claim[];
  /** Another set of rows, not the same ones with other traffic, has another name. */
  set: string;
  /** The apps in the picture when the rows are something else. Their streams end at the wall. */
  flows?: Claim[];
  /** Every row there is, in the order of the table, and what its columns are. */
  all: { app: string; name: string }[];
  heads: string[];
  /** The line above the rows. */
  count: string;
  /** What lies over the picture. */
  over?: JSX.Element;
  /** A click on the picture takes the moment, whatever it is on. */
  takesTime?: boolean;
  onPick: (key: string | null, t: number | null) => void;
  /** Shows the rest of the rows. By itself it turns the picture into the table. */
  onMore?: () => void;
  children: (spot: Spot) => JSX.Element;
}

/** An app keeps its shade from one screen to the next. */
let shades: ReadonlyMap<string, Shade> = NO_LANES.shades;

export default function Stage(props: Props) {
  let stage!: HTMLDivElement;
  const [height, setHeight] = createSignal(0);
  onMount(() => {
    const watch = new ResizeObserver(() => setHeight(stage.clientHeight));
    watch.observe(stage);
    onCleanup(() => watch.disconnect());
  });

  const bank = createAttention<HTMLDivElement>();
  // The row pointed at, in the picture or on the bank.
  const [onWater, setOnWater] = createSignal<string | null>(null);
  const [onBank, setOnBank] = createSignal<string | null>(null);

  const rows = createMemo(() => layRows(height(), shown().scale, shown().spacing));
  const createLanes = (claims: () => Claim[], room: () => number) => {
    let arranged = "";
    return createMemo<Lanes>(
      (was) => {
        const fresh = props.set !== arranged;
        arranged = props.set;
        const next = arrange(was, claims(), { room: room(), now: performance.now() / 1000, hold: bank.there() && !fresh, fresh });
        shades = next.shades;
        return next;
      },
      { ...NO_LANES, shades },
    );
  };
  const lanes = createLanes(() => props.claims, () => rows().room);
  const flows = createLanes(() => props.flows ?? [], () => MOST_LANES);
  const mapped = () => shown().picture === "map";
  /** Whether the streams go to the rows. Bars always do. */
  const joined = () => props.flows === undefined || shown().picture === "bars" || mapped();
  const drawn = () => (joined() ? lanes() : flows()).list;
  // A plate that is dragged matters more than what the pointer passes on the way.
  const only = () => {
    const app = dragged()?.app ?? onBank() ?? opened()?.app ?? null;
    return drawn().some((l) => l.app === app) ? app : null;
  };

  /** The rows on show, from the top. */
  const keys = createMemo<string[]>((was) => {
    if (!table()) return lanes().list.map((l) => l.app);
    const next = props.all.map((r) => r.app);
    return bank.there() ? keepPlaces(was, next) : next;
  }, []);
  // What Find need not offer, as it is right here. Those that found no room can be gone to by it.
  createEffect(() => setListed(new Set(props.gates ? keys() : [])));
  onCleanup(() => setListed(new Set<string>()));
  const nameOf = createMemo(() => new Map([...lanes().list, ...props.all].map((a) => [a.app, a.name])));
  const more = () => (table() ? 0 : props.claims.length - lanes().list.length);
  /** An empty list is none. */
  const role = () => (table() ? "table" : keys().length > 0 ? "list" : undefined);

  // How many gates have fallen since everything was cut off. They rise the same way.
  const [fallen, setFallen] = createSignal(cutOff() ? Infinity : 0);
  createEffect(() => {
    const to = cutOff() ? Infinity : 0;
    if (table() || shown().motion === "still") {
      setFallen(to);
      return;
    }
    const timer = setInterval(() => {
      setFallen((n) => (to > 0 ? (n >= MOST_LANES ? Infinity : n + 1) : Math.max(0, Math.min(n, MOST_LANES) - 1)));
      if (fallen() === to) clearInterval(timer);
    }, FALL_MS);
    onCleanup(() => clearInterval(timer));
  });

  const gates = createMemo<GateAt[]>(() =>
    lanes().list.map((l, i) => {
      const y = rowMiddle(rows(), i);
      if (!props.gates) return { y, shut: 0, cap: null };
      const g = gateFor(l.app, i < fallen());
      const drag = dragged();
      return {
        y,
        shut: drag?.app === l.app ? drag.depth : (g.plate ?? 0),
        // It holds a speed, so it says nothing about an amount.
        cap: props.scene.unit === "speed" && g.held && g.plate !== SHUT ? limitNow(l.app).cap : null,
      };
    }),
  );

  // Read for every frame, where a condition written in the JSX would make a new memo each time.
  const ends = () => (joined() ? gates() : null);

  /** The wall between the openings, from the top of the stage down. */
  const wall = createMemo(() => {
    const { first, height: row, open } = rows();
    const n = keys().length;
    const end = Math.max(height(), first + n * row);
    if (!props.gates) return [{ top: 0, height: end }];
    const pieces: { top: number; height: number }[] = [];
    let top = 0;
    for (let i = 0; i < n; i++) {
      const opening = first + row * (i + 0.5) - open / 2;
      pieces.push({ top, height: opening - top });
      top = opening + open;
    }
    return [...pieces, { top, height: end - top }];
  });

  return (
    <div
      class="stage"
      classList={{ "stage--table": table(), "stage--named": named() }}
      ref={stage}
      style={{
        "--first": `${rows().first}px`,
        "--row": `${rows().height}px`,
        "--open": `${rows().open}px`,
        "--plate": `${rows().plate}px`,
      }}
    >
      <Show when={!table()}>
        <Show
          when={mapped()}
          fallback={
            <Picture
              picture={shown().picture as Exclude<Kind, "map" | "table">}
              scene={props.scene}
              lanes={drawn()}
              gates={ends()}
              open={rows().open}
              only={only()}
              takesTime={props.takesTime}
              onPoint={setOnWater}
              onPick={props.onPick}
            />
          }
        >
          {/* It comes in a file of its own, the first time it is wanted. */}
          <Suspense>{props.map?.({ only, point: setOnWater })}</Suspense>
        </Show>
      </Show>
      {props.over}
      <div class="stage__rows" style={{ height: `${rows().first + keys().length * rows().height}px` }}>
        <For each={wall()}>{(p) => <i class="stage__wall" style={{ top: `${p.top}px`, height: `${Math.max(0, p.height)}px` }} />}</For>
        <p class="stage__count onland">
          <span classList={{ unseen: iconsOnly() }}>{props.count}</span>
        </p>
        <div class="stage__list" role={role()} aria-label={role() ? props.label : undefined} onKeyDown={alongRows} {...bank.handlers}>
          <Show when={table()}>
            <div class="stage__heads" role="row">
              <span role="columnheader" class="unseen">Name</span>
              <Show when={props.gates}>
                <span role="columnheader" class="unseen">Block</span>
              </Show>
              <Show when={named()}>
                <span aria-hidden="true">Name</span>
              </Show>
              <For each={props.heads}>
                {(head, i) => <span role="columnheader" classList={{ lane__line: i() === 0 }}>{head}</span>}
              </For>
            </div>
          </Show>
          <For each={keys()}>
            {(key, i) =>
              props.children({
                key,
                name: () => nameOf().get(key) ?? "",
                i,
                cut: () => i() < fallen(),
                pointed: () => onWater() === key,
                told: () => iconsOnly() && !table() && onBank() === key && dragged() === null,
                point: (on) => setOnBank((was) => (on ? key : was === key ? null : was)),
              })
            }
          </For>
        </div>
        <Show when={more() > 0}>
          <button
            type="button"
            class="link stage__more onland"
            style={{ "--shown": keys().length }}
            aria-label={iconsOnly() ? `+${more()} more` : undefined}
            inert={covered()}
            onClick={() => (props.onMore ? props.onMore() : changeLook({ picture: "table" }))}
          >
            {iconsOnly() ? `+${more()}` : `and ${more()} more`}
          </button>
        </Show>
      </div>
    </div>
  );
}

interface LaneProps {
  spot: Spot;
  /** The app whose icon it wears, or `null` for none. */
  icon: string | null;
  /** Whether it is an app, with a gate. */
  gate: boolean;
  /** The end of its name says the most, as with the name of a host. */
  tail?: boolean;
  /** Its second line, when it has no limit to tell of. */
  sub?: string;
  warn?: boolean;
  silent?: boolean;
  /** It is one of those the user picked out. */
  chosen?: boolean;
  /** Beside its name. */
  figure: JSX.Element;
  /** Along its foot. */
  bar?: JSX.Element;
  /** Beside its gate, as long as the bank has no room for words. */
  figures?: JSX.Element;
  /** Its columns in the table. */
  cells: JSX.Element;
  title?: string;
  /** What a click does. Rows that can be picked out are buttons that stay down. */
  onOpen?: () => void;
  picks?: boolean;
}

export function Lane(props: LaneProps) {
  const { spot } = props;
  const nameId = createUniqueId();
  const noteId = createUniqueId();
  const gate = () => (props.gate ? gateFor(spot.key, spot.cut()) : null);
  const note = () => gate()?.note || props.sub || "";
  return (
    <div
      class="lane"
      classList={{ "lane--pointed": spot.pointed(), "lane--silent": props.silent, "lane--chosen": props.chosen }}
      role={table() ? "row" : "listitem"}
      style={{ "--i": spot.i() }}
      onPointerEnter={() => spot.point(true)}
      onPointerLeave={() => spot.point(false)}
      onFocusIn={(e) => e.target.matches(":focus-visible") && spot.point(true)}
      onFocusOut={() => spot.point(false)}
    >
      <div class="lane__app onland" role={table() ? "rowheader" : undefined} inert={covered()}>
        <Show when={props.icon !== null}>
          <AppIcon app={props.icon!} name={spot.name()} />
        </Show>
        <span class="lane__words">
          <span class="lane__name" classList={{ "lane__name--tail": props.tail }} id={nameId}>
            <bdi>{spot.name()}</bdi>
          </span>
          <Show when={note()}>
            <span class="lane__note" classList={{ "lane__note--warn": props.warn && !gate()?.note }} id={noteId}>{note()}</span>
          </Show>
        </span>
        {props.figure}
        <Show when={props.bar && !table()}>
          <span class="lane__bar">{props.bar}</span>
        </Show>
        <Show when={props.onOpen}>
          {(open) => (
            <button
              type="button"
              class="lane__open"
              aria-labelledby={nameId}
              aria-describedby={note() ? noteId : undefined}
              aria-pressed={props.picks ? props.chosen === true : undefined}
              title={props.title}
              onClick={() => open()()}
            />
          )}
        </Show>
      </div>
      <Show when={props.gate}>
        <div class="lane__gate" role={table() ? "cell" : undefined}>
          <Gate app={spot.key} name={spot.name()} cut={spot.cut()} describedBy={gate()?.note ? noteId : undefined} />
          <Show when={spot.told()}>
            <div class="gate__says lane__flag" aria-hidden="true">
              <span class="lane__name">{spot.name()}</span>
              <span class="lane__note">{note()}</span>
              {props.figures}
            </div>
          </Show>
        </div>
      </Show>
      <Show when={table()}>
        <div class="lane__cells" role="none">
          <Show when={named()}>
            <span class="lane__name" aria-hidden="true">{spot.name()}</span>
          </Show>
          {props.cells}
        </div>
      </Show>
    </div>
  );
}
