// The picture on the water: it follows the clock, and a panel says what was going on at the moment
// that is pointed at.
import { batch, createEffect, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { formatRate } from "../format";
import { formatClockSeconds, trackClock } from "../live";
import { shown } from "../look/lookStore";
import Rate from "../Rate";
import { rateUnit } from "../rateUnitStore";
import type { Lane } from "./lanes";
import { createPainter, track, type GateAt, type Painter, type View } from "./paint";
import { moment, type Moment, type Water } from "./streams";

/** Time between frames while nothing but the water moves. */
const REST_MS = 1000 / 30 - 4;
/** Apps named in the panel. */
const NAMED = 3;
const MARKS_S = [0, 15, 30, 45, 60];

interface Props {
  picture: View["picture"];
  water: Water;
  lanes: Lane[];
  /** One for each lane. */
  gates: GateAt[];
  /** Height of an open gate. */
  open: number;
  /** Seconds on show. */
  span: number;
  only: string | null;
  /** The app under the pointer, on a stream or beside a bar. */
  onPoint: (app: string | null) => void;
  /** A click, and the app it was on. */
  onPick: (app: string | null) => void;
}

interface Reading {
  x: number;
  y: number;
  moment: Moment;
  /** The app whose stream or bar is pointed at. */
  app: string | null;
}

export default function Picture(props: Props) {
  let box!: HTMLDivElement;
  let canvas!: HTMLCanvasElement;
  let panel: HTMLDivElement | undefined;
  let painter: Painter;

  const [size, setSize] = createSignal({ width: 0, height: 0 });
  // Where the pointer is, and the moment picked with the keyboard.
  const [pointer, setPointer] = createSignal<{ x: number; y: number } | null>(null);
  const [picked, setPicked] = createSignal<number | null>(null);
  const [reading, setReading] = createSignal<Reading | null>(null);
  // Counts the times a font arrived, as text on a canvas does not change by itself.
  const [fonts, setFonts] = createSignal(0);

  const still = () => shown().motion === "still";

  // The right edge runs with the clock, a little behind the newest second so that it is always known.
  let offset: number | null = null;
  let newest = 0;
  createEffect(() => {
    const t = props.water.at[props.water.at.length - 1];
    if (t === undefined || t === newest) return;
    newest = t;
    offset = trackClock(offset, t, Date.now() / 1000);
  });
  const edge = () => (still() ? newest || Date.now() / 1000 : Date.now() / 1000 + (offset ?? 0));

  function view(): View {
    const look = shown();
    const { width, height } = size();
    const to = edge();
    const v: View = {
      picture: props.picture,
      width,
      height,
      wall: width - 6,
      ink: { palette: look.palette, scale: look.scale, display: look.fonts.display, displayScale: look.fonts.displayScale, faces: fonts() },
      unit: rateUnit(),
      water: props.water,
      lanes: props.lanes,
      gates: props.gates,
      open: props.open,
      from: to - props.span,
      to,
      marks: MARKS_S.map((s) => ({ t: to - s, text: s === 0 ? "now" : `${s} s ago` })),
      only: props.only,
      cursor: null,
      streaks: look.motion === "full",
      still: still(),
    };
    return { ...v, cursor: cursorIn(v) };
  }

  function cursorIn(v: View): number | null {
    if (v.picture === "bars" || v.water.at.length === 0) return null;
    const p = pointer();
    if (p === null) {
      const t = picked();
      return t === null ? null : Math.min(v.to, Math.max(v.from, t));
    }
    const { from, to } = track(v);
    return p.x < from || p.x > to ? null : v.to - ((to - p.x) / (to - from)) * (v.to - v.from);
  }

  /** What the panel says about the frame that was just drawn. */
  function read(v: View): Reading | null {
    const p = pointer();
    if (v.picture === "bars") {
      const i = p === null ? -1 : v.gates.findIndex((g) => Math.abs(g.y - p.y) < v.open);
      const m = i < 0 ? null : moment(v.water, v.to);
      return m && { x: p!.x, y: p!.y, moment: m, app: v.lanes[i].app };
    }
    const m = v.cursor === null ? null : moment(v.water, v.cursor);
    if (m === null) return null;
    const { from, to } = track(v);
    const x = p?.x ?? to - ((v.to - v.cursor!) / (v.to - v.from)) * (to - from);
    return { x, y: p?.y ?? v.height / 3, moment: m, app: p ? painter.at(p.x, p.y) : null };
  }

  function paint(ms: number): boolean {
    const v = view();
    if (v.width === 0 || v.height === 0) return false;
    const moving = painter.draw(v, ms);
    const next = read(v);
    const was = reading();
    const same =
      next === was ||
      (next !== null && was !== null && next.moment.at === was.moment.at && next.app === was.app && Math.abs(next.x - was.x) < 0.5 && next.y === was.y);
    if (!same) {
      batch(() => {
        setReading(next);
        if (next?.app !== was?.app) props.onPoint(next?.app ?? null);
      });
    }
    return moving;
  }

  onMount(() => {
    painter = createPainter(box, canvas);
    onCleanup(() => painter.close());
    const watch = new ResizeObserver(() => setSize({ width: box.clientWidth, height: box.clientHeight }));
    watch.observe(box);
    onCleanup(() => watch.disconnect());

    let frame = 0;
    let drawn = -Infinity;
    // True until a frame finds everything at its place.
    let moving = true;
    const run = (ms: number) => {
      frame = requestAnimationFrame(run);
      if (!moving && ms - drawn < REST_MS) return;
      drawn = ms;
      moving = paint(ms);
    };
    // Whatever changes gets the next frame. Without motion that is all there is to draw.
    createEffect(() => {
      view();
      moving = true;
      if (!still()) return;
      const once = requestAnimationFrame(paint);
      onCleanup(() => cancelAnimationFrame(once));
    });
    createEffect(() => {
      if (still()) return;
      frame = requestAnimationFrame(run);
      onCleanup(() => cancelAnimationFrame(frame));
    });
  });
  createEffect(() => {
    const { display } = shown().fonts;
    const faces = [`italic 400 15px ${display}`, `italic 500 20px ${display}`];
    void Promise.all(faces.map((f) => document.fonts.load(f))).then(() => setFonts((n) => n + 1), () => {});
  });

  const timed = () => props.picture !== "bars";
  const key = (e: KeyboardEvent) => {
    const steps: Record<string, number> = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -10, PageUp: 10 };
    const now = edge();
    const at = picked() ?? now;
    let to: number | null;
    if (e.key in steps) to = at + steps[e.key];
    else if (e.key === "Home") to = now - props.span + 1;
    else if (e.key === "End") to = now;
    else if (e.key === "Escape" && picked() !== null) to = null;
    else return;
    e.preventDefault();
    e.stopPropagation();
    setPicked(to === null ? null : Math.min(now, Math.max(now - props.span + 1, to)));
  };
  const words = () => {
    const r = reading();
    if (r === null) return "Use the arrow keys to read a moment";
    const rate = (bps: number) => formatRate(bps, rateUnit());
    const apps = r.moment.apps.slice(0, NAMED).map((a) => `${a.name} ${rate(a.down + a.up)}`);
    return `${formatClockSeconds(r.moment.at)}, ${rate(r.moment.down)} down, ${rate(r.moment.up)} up. ${apps.join(", ")}`;
  };

  /** The busiest apps of the moment, and the one that is pointed at. */
  const listed = () => {
    const r = reading()!;
    const top = r.moment.apps.slice(0, NAMED);
    const own = r.moment.apps.find((a) => a.app === r.app);
    return own && !top.includes(own) ? [...top.slice(0, NAMED - 1), own] : top;
  };
  /** Beside the pointer, on the side with more room, and never over the edge. */
  const place = () => {
    const r = reading()!;
    const { width, height } = size();
    const [w, h] = [panel?.offsetWidth ?? 220, panel?.offsetHeight ?? 150];
    const left = r.x + 18 + w > width - 40 ? r.x - 18 - w : r.x + 18;
    return { left: `${Math.max(8, left)}px`, top: `${Math.max(4, Math.min(r.y - h / 2, height - h - 4))}px` };
  };

  return (
    <div
      class="picture"
      classList={{ "picture--on": reading()?.app != null }}
      ref={box}
      role={timed() ? "slider" : undefined}
      tabindex={timed() ? 0 : undefined}
      aria-label={timed() ? "Moment" : undefined}
      aria-valuemin={timed() ? 0 : undefined}
      aria-valuemax={timed() ? props.span : undefined}
      aria-valuenow={timed() ? Math.round(props.span - Math.max(0, edge() - (picked() ?? edge()))) : undefined}
      aria-valuetext={timed() ? words() : undefined}
      aria-hidden={timed() ? undefined : "true"}
      onKeyDown={key}
      onBlur={() => setPicked(null)}
      onPointerMove={(e) => {
        const r = box.getBoundingClientRect();
        setPointer({ x: e.clientX - r.left, y: e.clientY - r.top });
      }}
      onPointerLeave={() => setPointer(null)}
      onClick={() => props.onPick(reading()?.app ?? null)}
    >
      <canvas ref={canvas} aria-hidden="true" />
      <Show when={reading()}>
        {(r) => (
          <div class="readout" ref={panel} style={place()} aria-hidden="true">
            <Show
              when={props.picture !== "bars"}
              fallback={<span class="readout__app">{r().moment.apps.find((a) => a.app === r().app)?.name ?? props.lanes.find((l) => l.app === r().app)?.name}</span>}
            >
              <span class="readout__when flow">{formatClockSeconds(r().moment.at)}</span>
            </Show>
            <Rate bps={props.picture === "bars" ? (r().moment.apps.find((a) => a.app === r().app)?.down ?? 0) : r().moment.down} way="down" />
            <Rate bps={props.picture === "bars" ? (r().moment.apps.find((a) => a.app === r().app)?.up ?? 0) : r().moment.up} way="up" />
            <Show when={props.picture !== "bars" && r().moment.apps.length > 0}>
              <ul class="readout__apps">
                <For each={listed()}>
                  {(a) => (
                    <li classList={{ "readout__own": a.app === r().app }}>
                      <span class="readout__name">{a.name}</span>
                      <Rate bps={a.down + a.up} />
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          </div>
        )}
      </Show>
    </div>
  );
}
