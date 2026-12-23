// The picture on the water. A panel says what was going on at the moment that is pointed at.
import { batch, createEffect, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { formatBytes, formatRate } from "../format";
import { trackClock } from "../live";
import { shown } from "../look/lookStore";
import { plainName } from "../names";
import Rate, { Amount } from "../Rate";
import { rateUnit } from "../rateUnitStore";
import type { Lane } from "./lanes";
import { createPainter, track, type GateAt, type Painter, type View } from "./paint";
import type { Scene } from "./scene";
import type { Moment } from "./streams";

/** Time between frames while nothing but the water moves. */
const REST_MS = 1000 / 30 - 4;
/** Waking up this long before the next one is due is early enough. */
const EARLY_MS = 5;
/** Apps named in the panel. */
const NAMED = 3;

interface Props {
  picture: View["picture"];
  scene: Scene;
  lanes: Lane[];
  /** One for each lane, or `null` when the streams do not go to the rows beside the picture. */
  gates: GateAt[] | null;
  /** Height of an open gate. */
  open: number;
  only: string | null;
  /** A click takes the moment, whatever it is on. */
  takesTime?: boolean;
  /** The app under the pointer, on a stream or beside a bar. */
  onPoint: (app: string | null) => void;
  /** A click, the app it was on, and its time if the picture has any. */
  onPick: (app: string | null, t: number | null) => void;
}

interface Reading {
  x: number;
  y: number;
  /** What the panel is about: a moment, or the name of a bar. */
  title: string;
  down: number;
  up: number;
  apps: Moment["apps"];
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
  const amounts = () => props.scene.unit === "amount";

  // The right edge of a live picture runs with the clock, a little behind the newest second so that it is always known.
  let offset: number | null = null;
  let newest = 0;
  createEffect(() => {
    const { water, fixed } = props.scene;
    const t = water.at[water.at.length - 1];
    if (fixed !== null || t === undefined || t === newest) return;
    newest = t;
    offset = trackClock(offset, t, Date.now() / 1000);
  });
  const edge = () => props.scene.fixed?.to ?? (still() ? newest || Date.now() / 1000 : Date.now() / 1000 + (offset ?? 0));

  function view(): View {
    const look = shown();
    const { width, height } = size();
    const { scene } = props;
    const to = edge();
    const from = scene.fixed?.from ?? to - scene.span;
    const v: View = {
      picture: props.picture,
      key: scene.key,
      width,
      height,
      wall: width - 6,
      ink: { palette: look.palette, scale: look.scale, display: look.fonts.display, displayScale: look.fonts.displayScale, faces: fonts() },
      unit: amounts() ? "amount" : rateUnit(),
      each: scene.each,
      floor: scene.floor,
      veil: scene.veil,
      water: scene.water,
      bars: scene.bars,
      lanes: props.lanes,
      gates: props.gates,
      open: props.open,
      from,
      to,
      live: scene.fixed === null,
      marks: scene.marks(from, to),
      only: props.only,
      cursor: null,
      streaks: look.motion === "full" && scene.fixed === null,
      still: still(),
    };
    return { ...v, cursor: cursorIn(v) };
  }

  function cursorIn(v: View): number | null {
    if (v.picture === "bars" || v.water.at.length === 0) return null;
    const p = pointer();
    let t = picked();
    if (p !== null) {
      const { from, to } = track(v);
      if (p.x < from || p.x > to) return null;
      t = v.to - ((to - p.x) / (to - from)) * (v.to - v.from);
    }
    return t === null ? null : props.scene.snap(Math.min(v.to, Math.max(v.from, t)));
  }

  /** What the panel says about the frame that was just drawn. */
  function read(v: View): Reading | null {
    const p = pointer();
    if (v.picture === "bars") {
      const i = p === null || v.gates === null ? -1 : v.gates.findIndex((g) => Math.abs(g.y - p.y) < v.open);
      if (i < 0) return null;
      const { app, name } = v.lanes[i];
      return { x: p!.x, y: p!.y, title: plainName(app, name), ...v.bars(app), apps: [], app };
    }
    const m = v.cursor === null ? null : props.scene.read(v.cursor);
    if (m === null) return null;
    const { from, to } = track(v);
    const x = p?.x ?? to - ((v.to - v.cursor!) / (v.to - v.from)) * (to - from);
    const { down, up, apps } = m;
    return { x, y: p?.y ?? v.height / 3, title: props.scene.when(m), down, up, apps, app: p ? painter.at(p.x, p.y) : null };
  }

  function paint(ms: number): boolean {
    const v = view();
    if (v.width === 0 || v.height === 0) return false;
    const moving = painter.draw(v, ms);
    const next = read(v);
    const was = reading();
    const same =
      next === was ||
      (next !== null &&
        was !== null &&
        next.title === was.title &&
        next.app === was.app &&
        next.down === was.down &&
        next.up === was.up &&
        Math.abs(next.x - was.x) < 0.5 &&
        next.y === was.y);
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

    let frame = 0;
    let alarm: ReturnType<typeof setTimeout> | undefined;
    let drawn = -Infinity;
    // True until a frame finds everything at its place.
    let moving = true;
    const flows = () => props.scene.fixed === null && props.scene.water.at.length > 0 && !still();
    const ask = () => {
      clearTimeout(alarm);
      if (frame === 0) frame = requestAnimationFrame(run);
    };
    const run = (ms: number) => {
      frame = 0;
      if (moving || ms - drawn >= REST_MS) {
        drawn = ms;
        moving = paint(ms);
      }
      if (moving) ask();
      // A fast screen has many frames in between, and each of them would keep the whole page busy.
      else if (flows()) alarm = setTimeout(ask, Math.max(0, drawn + REST_MS - EARLY_MS - performance.now()));
    };
    // Whatever changes gets the next frame. Where nothing flows there are no others.
    createEffect(() => {
      view();
      moving = true;
      ask();
    });
    // This comes when the page is laid out and not on the screen yet. To wait for the next frame would show the last
    // picture once more, stretched over the new size. The stage watches its height from before there was a picture, so
    // it hears first, and the gates are at their places by now.
    const watch = new ResizeObserver(() => {
      setSize({ width: box.clientWidth, height: box.clientHeight });
      cancelAnimationFrame(frame);
      moving = true;
      // The time of this frame, as `requestAnimationFrame` has it, so that nothing moves on twice in it.
      run(Number(document.timeline.currentTime));
    });
    watch.observe(box);
    onCleanup(() => {
      watch.disconnect();
      clearTimeout(alarm);
      cancelAnimationFrame(frame);
    });
  });
  createEffect(() => {
    const { display } = shown().fonts;
    const faces = [`italic 400 15px ${display}`, `italic 500 20px ${display}`];
    void Promise.all(faces.map((f) => document.fonts.load(f))).then(() => setFonts((n) => n + 1), () => {});
  });

  const timed = () => props.picture !== "bars";
  const key = (e: KeyboardEvent) => {
    if (!timed()) return;
    const steps: Record<string, number> = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -10, PageUp: 10 };
    const { scene } = props;
    const now = edge();
    // Not on the very ends, which belong to what is beside them.
    const [first, last] = [(scene.fixed?.from ?? now - scene.span) + 1, scene.fixed ? now - 1 : now];
    const at = picked();
    let to: number | null;
    if (e.key in steps) to = at === null ? last : scene.snap(at) + steps[e.key] * scene.step;
    else if (e.key === "Home") to = first;
    else if (e.key === "End") to = last;
    else if (e.key === "Escape" && at !== null) to = null;
    else if ((e.key === "Enter" || e.key === " ") && at !== null) {
      e.preventDefault();
      props.onPick(null, at);
      return;
    } else return;
    e.preventDefault();
    e.stopPropagation();
    setPicked(to === null ? null : Math.min(last, Math.max(first, to)));
  };
  const say = (n: number) => (amounts() ? formatBytes(n) : formatRate(n, rateUnit()));
  const words = () => {
    const r = reading();
    if (r === null) return "Use the arrow keys to read a moment";
    const apps = r.apps.slice(0, NAMED).map((a) => `${a.name} ${say(a.down + a.up)}`);
    return `${r.title}, ${say(r.down)} down, ${say(r.up)} up. ${apps.join(", ")}`;
  };

  /** The busiest apps of the moment, and the one that is pointed at. */
  const listed = () => {
    const { apps, app } = reading()!;
    const top = apps.slice(0, NAMED);
    const own = apps.find((a) => a.app === app);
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
  const seconds = () => {
    const from = edge() - props.scene.span;
    return Math.round(Math.min(props.scene.span, Math.max(0, (picked() ?? edge()) - from)));
  };
  const Figure = (at: { n: number; way?: "down" | "up" }) => (
    <Show when={amounts()} fallback={<Rate bps={at.n} way={at.way} />}>
      <Amount bytes={at.n} way={at.way} />
    </Show>
  );

  return (
    <div
      class="picture"
      classList={{ "picture--on": reading() !== null && (props.takesTime === true || reading()!.app !== null) }}
      ref={box}
      role={timed() ? "slider" : undefined}
      tabindex={timed() ? 0 : undefined}
      aria-label={timed() ? "Moment" : undefined}
      aria-valuemin={timed() ? 0 : undefined}
      aria-valuemax={timed() ? Math.round(props.scene.span) : undefined}
      aria-valuenow={timed() ? seconds() : undefined}
      aria-valuetext={timed() ? words() : undefined}
      aria-hidden={timed() ? undefined : "true"}
      onKeyDown={key}
      onBlur={() => setPicked(null)}
      onPointerMove={(e) => {
        const r = box.getBoundingClientRect();
        setPointer({ x: e.clientX - r.left, y: e.clientY - r.top });
      }}
      onPointerLeave={() => setPointer(null)}
      onClick={() => props.onPick(reading()?.app ?? null, cursorIn(view()))}
    >
      <canvas ref={canvas} aria-hidden="true" />
      <Show when={reading()}>
        {(r) => (
          <div class="readout" ref={panel} style={place()} aria-hidden="true">
            <span class={timed() ? "readout__when flow" : "readout__app"}>{r().title}</span>
            <Figure n={r().down} way="down" />
            <Figure n={r().up} way="up" />
            <Show when={r().apps.length > 0}>
              <ul class="readout__apps">
                <For each={listed()}>
                  {(a) => (
                    <li classList={{ "readout__own": a.app === r().app }}>
                      <span class="readout__name">{a.name}</span>
                      <Figure n={a.down + a.up} />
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
