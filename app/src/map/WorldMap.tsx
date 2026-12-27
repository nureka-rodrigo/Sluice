// The world, with its countries as dark as much moved to and from them, and lines to those that something is
// connected to. The outlines and the lines are two drawings, so that a line that changes does not have the world
// drawn again.
import { batch, createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { formatBytes, formatRate } from "../format";
import { countryName } from "../lists";
import { shown } from "../look/lookStore";
import Rate, { Amount } from "../Rate";
import { rateUnit } from "../rateUnitStore";
import "../style/map.css";
import { lineTo, thickness } from "./lines";
import { mergeSpots, shadeOf, shadeSteps, type Merged, type Moved, type Outline, type Places } from "./places";
import { MAP } from "./project";
import { mapShades } from "./shades";
import { HOME, kept, MOST_ZOOM, zoomed, type View } from "./view";
import world from "./world.json";

const WORLD = world as unknown as Outline[];
const PLACES = new Map(WORLD.map((o) => [o[0], o]));

/** The wall along the edge of the picture. */
const WALL = 6;
/** Numbers closer than this, at normal text size, are one. */
const GAP = 34;
/** A country smaller than this has a dot. */
const SMALL = 7;
/** Pixels that the pointer may move in a click. */
const CLICK = 4;
/** What a key or a button does to the view. */
const NEARER = 1.6;
const MOVE = 70;
/** Countries named in the panel of a number that stands for several. */
const NAMED = 5;

const NOTHING: Moved = { count: 0, down: 0, up: 0 };
const added = (all: Moved[]): Moved =>
  all.reduce((n, m) => ({ count: n.count + m.count, down: n.down + m.down, up: n.up + m.up }), NOTHING);
const both = (m: Moved) => m.down + m.up;
const counted = (n: number, what: string) => `${n.toLocaleString("en-US")} ${what}${n === 1 ? "" : "s"}`;

interface Props {
  /** The connections that are open, or `null` where the map is about the past. */
  open: Places | null;
  /** What moved in `time`, or `null` when it is not known. */
  moved: Places | null;
  time: string;
  /** Where the lines begin. */
  home: string | null;
  /** The country whose row is pointed at. */
  pointed: string | null;
  chosen?: ReadonlySet<string>;
  onPoint?: (code: string | null) => void;
  onPick: (code: string) => void;
  /** What a click does. */
  pickTitle: string;
}

export default function WorldMap(props: Props) {
  let box!: HTMLDivElement;
  let panel: HTMLDivElement | undefined;
  let legend!: HTMLDivElement;
  const [size, setSize] = createSignal({ width: 0, height: 0 });
  /** What the legend takes from the bottom. */
  const [foot, setFoot] = createSignal(0);
  const [view, setView] = createSignal<View>(HOME);
  const [pointer, setPointer] = createSignal<{ x: number; y: number; codes: string[] } | null>(null);
  const [dragging, setDragging] = createSignal(false);

  onMount(() => {
    const watch = new ResizeObserver(() => {
      setSize({ width: box.clientWidth, height: box.clientHeight });
      setFoot(legend.offsetHeight);
      setView((v) => kept(v, size()));
    });
    watch.observe(box);
    watch.observe(legend);
    onCleanup(() => watch.disconnect());
  });

  /** All of the map in the middle of the water, above the legend. */
  const fit = createMemo(() => {
    const { width } = size();
    const height = size().height - foot();
    const scale = Math.max(0, Math.min((width - WALL) / MAP.width, height / MAP.height));
    return { scale, x: (width - WALL - MAP.width * scale) / 2, y: (height - MAP.height * scale) / 2 };
  });
  const scale = () => fit().scale * view().k;
  const corner = () => ({ x: view().x + fit().x * view().k, y: view().y + fit().y * view().k });
  const spotOf = (code: string) => {
    const place = PLACES.get(code);
    return place ? { x: corner().x + place[1] * scale(), y: corner().y + place[2] * scale() } : null;
  };

  const shades = createMemo(() => mapShades(shown().palette));
  const steps = createMemo(() => shadeSteps(Math.max(0, ...[...(props.moved?.by.values() ?? [])].map(both))));
  const shade = (code: string | null) => (code === null ? 0 : shadeOf(both(props.moved?.by.get(code) ?? NOTHING), steps()));

  const isSmall = (o: Outline) => o[0] !== null && o[3] * scale() < SMALL;
  const dots = createMemo(() => WORLD.filter((o) => isSmall(o) && (props.moved?.by.has(o[0]!) || props.open?.by.has(o[0]!))));

  // Where the numbers stand goes by which countries there are, and not by their speeds.
  const names = createMemo(() => [...(props.open?.by.keys() ?? [])].filter((c) => PLACES.has(c)).sort().join());
  const merged = createMemo(() => {
    const spots = names() === "" ? [] : names().split(",").map((code) => ({ code, x: PLACES.get(code)![1], y: PLACES.get(code)![2] }));
    return scale() === 0 ? [] : mergeSpots(spots, scale(), GAP * shown().scale);
  });
  const numbers = createMemo(() => merged().map((m) => ({ ...m, x: m.x + corner().x, y: m.y + corner().y })));
  const openIn = (codes: string[]) => added(codes.map((c) => props.open?.by.get(c) ?? NOTHING));
  /** A number out of sight cannot be gone to by the keyboard. */
  const inSight = (m: Merged) => m.x > 0 && m.y > 0 && m.x < size().width - WALL && m.y < size().height;
  const keys = createMemo(() => numbers().filter(inSight).map((m) => m.codes.join()));
  const byKey = createMemo(() => new Map(numbers().map((m) => [m.codes.join(), m])));

  const lines = createMemo(() => {
    const from = props.home === null ? null : spotOf(props.home);
    if (from === null) return [];
    return numbers()
      .filter((m) => !m.codes.includes(props.home!))
      .map((to) => {
        const { down, up } = openIn(to.codes);
        const [d, u] = [thickness(down), thickness(up)];
        return {
          wide: d + u,
          middle: lineTo(from, to, 0),
          down: d > 0 ? { path: lineTo(from, to, -u / 2), wide: d } : null,
          up: u > 0 ? { path: lineTo(from, to, d / 2), wide: u } : null,
        };
      })
      .sort((a, b) => a.wide - b.wide);
  });

  const nameOf = (codes: string[]) => (codes.length === 1 ? countryName(codes[0]) : `${countryName(busiest(codes))} and ${codes.length - 1} more`);
  const busiest = (codes: string[]) =>
    codes.reduce((a, b) => (both(props.open?.by.get(b) ?? NOTHING) > both(props.open?.by.get(a) ?? NOTHING) ? b : a));
  const say = (codes: string[]) => {
    const m = openIn(codes);
    return `${nameOf(codes)}, ${counted(m.count, "connection")}, ${formatRate(m.down, rateUnit())} down, ${formatRate(m.up, rateUnit())} up`;
  };

  const zoom = (by: number, at?: { x: number; y: number }) =>
    setView((v) => zoomed(v, by, at ?? { x: (size().width - WALL) / 2, y: size().height / 2 }, size()));
  const move = (x: number, y: number) => setView((v) => kept({ ...v, x: v.x + x, y: v.y + y }, size()));
  const key = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    const does: Record<string, () => void> = {
      "+": () => zoom(NEARER),
      "=": () => zoom(NEARER),
      "-": () => zoom(1 / NEARER),
      "0": () => setView(HOME),
      ArrowLeft: () => move(MOVE, 0),
      ArrowRight: () => move(-MOVE, 0),
      ArrowUp: () => move(0, MOVE),
      ArrowDown: () => move(0, -MOVE),
    };
    if (!Object.hasOwn(does, e.key)) return;
    e.preventDefault();
    e.stopPropagation();
    does[e.key]();
  };

  const at = (e: MouseEvent) => {
    const r = box.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const codesOf = (on: Element | null) => on?.closest<HTMLElement>("[data-codes]")?.dataset.codes?.split(",") ?? [];
  const codesAt = (e: Event) => codesOf(e.target as Element);
  const point = (to: { x: number; y: number; codes: string[] } | null) => {
    const code = to?.codes.length === 1 ? to.codes[0] : null;
    if (code !== told()) props.onPoint?.(code);
    setPointer(to);
  };
  const told = () => (pointer()?.codes.length === 1 ? pointer()!.codes[0] : null);
  // The map can move under a pointer that rests, and then something else is below it.
  createEffect(
    on(
      view,
      () => {
        const p = pointer();
        if (p === null) return;
        const r = box.getBoundingClientRect();
        point({ ...p, codes: codesOf(document.elementFromPoint(p.x + r.left, p.y + r.top)) });
      },
      { defer: true },
    ),
  );

  let dragged = false;
  const grab = (down: PointerEvent) => {
    if (down.button !== 0 || (down.target as Element).closest(".map__zoom, .map__legend")) return;
    dragged = false;
    let last = { x: down.clientX, y: down.clientY };
    const drag = (e: PointerEvent) => {
      if (!dragged && Math.hypot(e.clientX - down.clientX, e.clientY - down.clientY) <= CLICK) return;
      dragged = true;
      setDragging(true);
      point(null);
      move(e.clientX - last.x, e.clientY - last.y);
      last = { x: e.clientX, y: e.clientY };
    };
    const drop = () => {
      setDragging(false);
      window.removeEventListener("pointermove", drag);
      window.removeEventListener("pointerup", drop);
      window.removeEventListener("pointercancel", drop);
    };
    window.addEventListener("pointermove", drag);
    window.addEventListener("pointerup", drop);
    window.addEventListener("pointercancel", drop);
    onDrop = drop;
  };
  let onDrop = () => {};
  onCleanup(() => onDrop());

  /** A country where nothing is has nothing to show for a click. */
  const leads = (code: string) => props.open?.by.has(code) || (props.open === null && (props.moved?.by.has(code) || props.chosen?.has(code)));
  const pick = (codes: string[]) => {
    if (dragged || !codes.some(leads)) return;
    if (codes.length > 1 && view().k < MOST_ZOOM) {
      // The number is about to part, and the keyboard would be nowhere.
      zoom(NEARER * NEARER, byKey().get(codes.join()));
      box.focus({ preventScroll: true });
    } else props.onPick(busiest(codes));
  };

  /** Beside the pointer, on the side with more room, and never over the edge. */
  const place = () => {
    const p = pointer()!;
    const { width, height } = size();
    // It has no size before it is on the page.
    const [w, h] = [panel?.offsetWidth || 230 * shown().scale, panel?.offsetHeight || 150 * shown().scale];
    const left = p.x + 18 + w > width - 40 ? p.x - 18 - w : p.x + 18;
    return { left: `${Math.max(8, left)}px`, top: `${Math.max(4, Math.min(p.y - h / 2, height - h - 4))}px` };
  };
  /** What moved in the one country that is pointed at. */
  const movedIn = () => props.moved?.by.get(told() ?? "") ?? NOTHING;
  const inOrder = (codes: string[]) =>
    [...codes].sort((a, b) => both(props.open?.by.get(b) ?? NOTHING) - both(props.open?.by.get(a) ?? NOTHING)).slice(0, NAMED);
  const round = (bytes: number) => formatBytes(bytes).replace(".0 ", " ");
  const unknown = () => (props.open ?? props.moved)?.unknown ?? NOTHING;

  return (
    <div
      class="picture map"
      classList={{ "map--moves": view().k > 1, "map--moving": dragging(), "map--on": !dragging() && pointer()?.codes.some(leads) }}
      ref={box}
      role="group"
      tabindex={0}
      aria-label="World map"
      aria-description="Plus and minus zoom, 0 shows all of it, and the arrow keys move it"
      style={Object.fromEntries(shades().map((colour, i) => [`--shade-${i}`, colour]))}
      onKeyDown={key}
      onWheel={(e) => {
        e.preventDefault();
        batch(() => {
          setPointer((p) => ({ ...at(e), codes: p?.codes ?? [] }));
          zoom(1.0015 ** -e.deltaY, at(e));
        });
      }}
      onPointerDown={grab}
      onPointerMove={(e) => !dragging() && point({ ...at(e), codes: codesAt(e) })}
      onPointerLeave={() => point(null)}
      onClick={(e) => !(e.target as Element).closest("button") && pick(codesAt(e))}
    >
      <svg class="map__land" aria-hidden="true">
        <g transform={`translate(${corner().x} ${corner().y}) scale(${scale()})`}>
          <For each={WORLD}>
            {(o) => (
              <path
                d={o[4]}
                data-codes={o[0] ?? undefined}
                classList={{ map__chosen: o[0] !== null && props.chosen?.has(o[0]), map__pointed: o[0] !== null && (props.pointed === o[0] || told() === o[0]) }}
                style={{ fill: `var(--shade-${shade(o[0])})` }}
              />
            )}
          </For>
        </g>
        <For each={dots()}>
          {(o) => (
            <circle
              cx={corner().x + o[1] * scale()}
              cy={corner().y + o[2] * scale()}
              r={4}
              data-codes={o[0]!}
              classList={{ map__chosen: props.chosen?.has(o[0]!), map__pointed: props.pointed === o[0] || told() === o[0] }}
              style={{ fill: `var(--shade-${shade(o[0])})` }}
            />
          )}
        </For>
      </svg>
      <svg class="map__lines" aria-hidden="true">
        <For each={lines()}>
          {(l) => (
            <>
              <path class="map__under" d={l.middle} style={{ "stroke-width": `${l.wide + 2.5}px` }} />
              <Show when={l.wide === 0}>
                <path class="map__idle" d={l.middle} />
              </Show>
              <Show when={l.down}>{(d) => <path class="map__down" d={d().path} style={{ "stroke-width": `${d().wide}px` }} />}</Show>
              <Show when={l.up}>{(u) => <path class="map__up" d={u().path} style={{ "stroke-width": `${u().wide}px` }} />}</Show>
            </>
          )}
        </For>
        <Show when={props.open !== null && props.home !== null && spotOf(props.home)}>
          {(here) => <circle class="map__home" cx={here().x} cy={here().y} r={4.5} />}
        </Show>
      </svg>
      <For each={keys()}>
        {(k) => {
          const codes = k.split(",");
          return (
            <button
              type="button"
              class="map__number flow"
              data-codes={k}
              style={{ left: `${byKey().get(k)?.x ?? 0}px`, top: `${byKey().get(k)?.y ?? 0}px` }}
              aria-label={say(codes)}
              aria-description={codes.length > 1 ? "Click to zoom in on them" : props.pickTitle}
              onClick={() => pick(codes)}
            >
              {openIn(codes).count.toLocaleString("en-US")}
            </button>
          );
        }}
      </For>

      <div class="map__legend" ref={legend}>
        <Show when={props.moved}>
          <span>{props.time}</span>
          <ul>
            <li><i style={{ background: "var(--shade-1)" }} />under {round(steps()[0])}</li>
            <li><i style={{ background: "var(--shade-2)" }} />{round(steps()[0])}</li>
            <li><i style={{ background: "var(--shade-3)" }} />{round(steps()[1])}</li>
            <li><i style={{ background: "var(--shade-4)" }} />{round(steps()[2])} or more</li>
          </ul>
          <Show when={both(unknown()) > 0}>
            <span class="map__unknown">
              Not known where <span class="flow">{props.open ? formatRate(both(unknown()), rateUnit()) : formatBytes(both(unknown()))}</span>
            </span>
          </Show>
        </Show>
      </div>
      <div class="map__zoom" role="group" aria-label="Zoom">
        <button type="button" aria-label="Zoom in" title="Zoom in" disabled={view().k >= MOST_ZOOM} onClick={() => zoom(NEARER)}>+</button>
        <button type="button" aria-label="Zoom out" title="Zoom out" disabled={view().k <= 1} onClick={() => zoom(1 / NEARER)}>{"\u2212"}</button>
      </div>

      <Show when={!dragging() && (pointer()?.codes.length ?? 0) > 0}>
        <div class="readout" ref={panel} style={place()} aria-hidden="true">
          <span class="readout__app">{nameOf(pointer()!.codes)}</span>
          <Show when={props.open}>
            <Show when={openIn(pointer()!.codes).count > 0} fallback={<span class="readout__when">No open connections</span>}>
              <Rate bps={openIn(pointer()!.codes).down} way="down" />
              <Rate bps={openIn(pointer()!.codes).up} way="up" />
              <span class="readout__when">{counted(openIn(pointer()!.codes).count, "open connection")}</span>
            </Show>
          </Show>
          <Show when={props.open === null && props.moved}>
            <Show when={movedIn().count > 0} fallback={<span class="readout__when">Nothing moved</span>}>
              <Amount bytes={movedIn().down} way="down" />
              <Amount bytes={movedIn().up} way="up" />
              <span class="readout__when">{counted(movedIn().count, "host")}</span>
            </Show>
          </Show>
          <Show when={props.open && pointer()!.codes.length === 1 && movedIn().count > 0}>
            <ul class="readout__apps">
              <li><span class="readout__name">{props.time}</span><Amount bytes={both(movedIn())} /></li>
            </ul>
          </Show>
          <Show when={pointer()!.codes.length > 1}>
            <ul class="readout__apps">
              <For each={inOrder(pointer()!.codes)}>
                {(code) => <li><span class="readout__name">{countryName(code)}</span><span class="flow">{props.open?.by.get(code)?.count ?? 0}</span></li>}
              </For>
            </ul>
          </Show>
        </div>
      </Show>
    </div>
  );
}
