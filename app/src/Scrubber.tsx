// The strip under History's picture. It shows all of the range, and picks a part of it: with a stroke
// over it, a click, or its two handles. The part in between can be moved as a whole.
import { createMemo, createSignal, Show } from "solid-js";
import { areaPath, brush, fraction, minSpan, moveHandle, moveWindow, pairOf, selectionOf, timeAt, type Pair, type Selection } from "./scrubberData";

interface Props {
  /** What moved in each bucket of the range. */
  values: number[];
  /** The whole range in unix seconds, and the length of one bucket in it. */
  window: [number, number];
  bucket: number;
  /** The part picked, or null for all of it. */
  value: Selection | null;
  onChange: (part: Selection | null) => void;
  /** A click, without a stroke. */
  onClick: (t: number) => void;
  /** A part in words, and one of its ends. */
  say: (part: Selection | null) => string;
  sayEnd: (t: number, which: "from" | "to") => string;
  /** What the button says that leaves the part. */
  whole: string;
}

const BOX = { width: 1000, height: 48 };
/** A stroke is longer than this, in pixels. */
const STROKE = 5;

type Hold = { x: number; t: number; pair: Pair; what: "from" | "to" | "all" | "new" };

export default function Scrubber(props: Props) {
  let track!: HTMLDivElement;
  const lo = () => props.window[0];
  const hi = () => props.window[1];
  // The strip follows the pointer, and the rest of the screen is asked once, when it lets go.
  const [drag, setDrag] = createSignal<Pair | null>(null);
  const pair = createMemo(() => drag() ?? pairOf(props.value, lo(), hi()));
  const picked = () => drag() !== null || props.value !== null;
  const path = createMemo(() => areaPath(props.values, BOX.width, BOX.height));
  const left = () => fraction(pair().from, lo(), hi()) * 100;
  const right = () => fraction(pair().to, lo(), hi()) * 100;
  const asPart = (p: Pair) => selectionOf(p, lo(), hi(), props.bucket);
  const commit = (p: Pair) => props.onChange(asPart(p));
  /** An end as it will be once it is let go. */
  const end = (which: "from" | "to") => asPart(pair())?.[which] ?? pair()[which];

  let hold: Hold | null = null;
  const timeOf = (e: PointerEvent) => {
    const r = track.getBoundingClientRect();
    return timeAt((e.clientX - r.left) / Math.max(1, r.width), lo(), hi());
  };
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    const part = (e.target as Element).closest<HTMLElement>("[data-hold]");
    const what = (part?.dataset.hold ?? "new") as Hold["what"];
    hold = { x: e.clientX, t: timeOf(e), pair: pair(), what };
    track.setPointerCapture(e.pointerId);
    e.preventDefault();
    part?.focus();
  };
  const move = (e: PointerEvent) => {
    if (hold === null || (drag() === null && Math.abs(e.clientX - hold.x) < STROKE)) return;
    const t = timeOf(e);
    const { what, pair: was } = hold;
    if (what === "new") setDrag(brush(hold.t, t, lo(), hi(), props.bucket));
    else if (what === "all") setDrag(moveWindow(was, t - hold.t, lo(), hi(), props.bucket));
    else setDrag(moveHandle(was, what, t, lo(), hi(), props.bucket));
  };
  const up = () => {
    const [was, to] = [hold, drag()];
    hold = null;
    setDrag(null);
    if (to !== null) commit(to);
    else if (was?.what === "new") props.onClick(was.t);
  };

  const steps: Record<string, number> = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageDown: -10, PageUp: 10 };
  const key = (what: "from" | "to" | "all") => (e: KeyboardEvent) => {
    const p = pair();
    const by = (steps[e.key] ?? 0) * props.bucket * (e.shiftKey ? 10 : 1);
    const ends: Record<string, number> = { Home: lo(), End: hi() };
    if (by === 0 && !(e.key in ends)) return;
    e.preventDefault();
    if (what === "all") commit(moveWindow(p, by || ends[e.key] - p.from, lo(), hi(), props.bucket));
    else commit(moveHandle(p, what, by ? p[what] + by : ends[e.key], lo(), hi(), props.bucket));
  };

  const handle = (which: "from" | "to") => (
    <div
      class="scrub__handle"
      data-hold={which}
      style={{ left: `${which === "from" ? left() : right()}%` }}
      role="slider"
      tabindex={0}
      aria-label={which === "from" ? "Start of the time on show" : "End of the time on show"}
      aria-valuemin={which === "from" ? lo() : pair().from + minSpan(props.bucket)}
      aria-valuemax={which === "from" ? pair().to - minSpan(props.bucket) : hi()}
      aria-valuenow={pair()[which]}
      aria-valuetext={which === "to" && asPart(pair())?.to == null ? "now" : props.sayEnd(end(which), which)}
      onKeyDown={key(which)}
    />
  );

  return (
    <div class="scrub">
      <div
        class="scrub__track"
        classList={{ "scrub__track--held": drag() !== null }}
        ref={track}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={() => {
          hold = null;
          setDrag(null);
        }}
      >
        <svg class="scrub__area" viewBox={`0 0 ${BOX.width} ${BOX.height}`} preserveAspectRatio="none" aria-hidden="true">
          <path d={path()} />
        </svg>
        <i class="scrub__off" style={{ left: "0", width: `${left()}%` }} />
        <i class="scrub__off" style={{ right: "0", width: `${100 - right()}%` }} />
        <Show when={picked()}>
          <div
            class="scrub__part"
            data-hold="all"
            style={{ left: `${left()}%`, width: `${Math.max(0, right() - left())}%` }}
            role="slider"
            tabindex={0}
            aria-label="Time on show"
            aria-valuemin={lo()}
            aria-valuemax={hi()}
            aria-valuenow={pair().from}
            aria-valuetext={props.say(asPart(pair()))}
            onKeyDown={key("all")}
          />
        </Show>
        {handle("from")}
        {handle("to")}
        <Show when={drag()}>
          <span class="scrub__says flow" style={{ left: `${(left() + right()) / 2}%` }} aria-hidden="true">
            {props.say(asPart(pair()))}
          </span>
        </Show>
      </div>
      <Show when={props.value !== null} fallback={<p class="scrub__hint">Drag over it to pick a part</p>}>
        <button type="button" class="link scrub__whole" onClick={() => props.onChange(null)}>
          {props.whole}
        </button>
      </Show>
    </div>
  );
}
