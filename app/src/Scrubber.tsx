import { createMemo, createSignal, Show } from "solid-js";
import { bucketTime } from "./historyData";
import {
  areaPath,
  fraction,
  minSpan,
  moveHandle,
  moveWindow,
  pairOf,
  selectionOf,
  timeAt,
  type Pair,
  type Selection,
} from "./scrubberData";

interface Props {
  /** Total bytes per bucket over the whole range, and where it starts. */
  values: number[];
  /** The whole range, `[lo, hi]` in unix seconds, and the length of one bucket in it. */
  window: [number, number];
  bucket: number;
  /** The part picked, or null for all of it. */
  value: Selection | null;
  onChange: (sel: Selection | null) => void;
  disabled?: boolean;
}

const W = 1000;
const H = 48;

/**
 * A strip under the graph that shows the whole range and lets the user pick
 * part of it: two handles, dragged or moved with the arrow keys. The graph,
 * the lists and the totals follow the picked part.
 */
export default function Scrubber(props: Props) {
  let track!: HTMLDivElement;
  const lo = () => props.window[0];
  const hi = () => props.window[1];
  // While a handle is dragged the strip follows the pointer, and the screen is asked once, on release.
  const [drag, setDrag] = createSignal<Pair | null>(null);
  const pair = createMemo(() => drag() ?? pairOf(props.value, lo(), hi()));
  const path = createMemo(() => areaPath(props.values, W, H));
  const left = () => fraction(pair().from, lo(), hi()) * 100;
  const right = () => fraction(pair().to, lo(), hi()) * 100;

  const commit = (p: Pair) => props.onChange(selectionOf(p, lo(), hi(), props.bucket));

  const timeAtPointer = (e: PointerEvent) => {
    const r = track.getBoundingClientRect();
    return timeAt(r.width > 0 ? (e.clientX - r.left) / r.width : 0, lo(), hi());
  };

  // Where a drag of the whole window began: the time under the pointer and the handles then.
  let grab: { t: number; pair: Pair } | null = null;

  const onGripDown = (e: PointerEvent) => {
    if (props.disabled || e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    e.preventDefault();
    el.focus();
    grab = { t: timeAtPointer(e), pair: pair() };
    setDrag(grab.pair);
  };
  const onGripMove = (e: PointerEvent) => {
    if (grab === null || drag() === null) return;
    setDrag(moveWindow(grab.pair, timeAtPointer(e) - grab.t, lo(), hi(), props.bucket));
  };
  const onGripUp = (e: PointerEvent) => {
    grab = null;
    onPointerUp(e);
  };
  const onGripKey = (e: KeyboardEvent) => {
    if (props.disabled) return;
    const step = props.bucket * (e.shiftKey ? 10 : 1);
    const dir = e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : 0;
    if (dir === 0) return;
    e.preventDefault();
    commit(moveWindow(pair(), dir * step, lo(), hi(), props.bucket));
  };

  const onPointerDown = (e: PointerEvent) => {
    if (props.disabled || e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    e.preventDefault();
    el.focus();
    setDrag(pair());
  };
  const onPointerMove = (which: "from" | "to") => (e: PointerEvent) => {
    const cur = drag();
    if (cur === null) return;
    setDrag(moveHandle(cur, which, timeAtPointer(e), lo(), hi(), props.bucket));
  };
  const onPointerUp = (e: PointerEvent) => {
    const cur = drag();
    if (cur === null) return;
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    setDrag(null);
    commit(cur);
  };

  const onKeyDown = (which: "from" | "to") => (e: KeyboardEvent) => {
    if (props.disabled) return;
    const cur = pair();
    const step = props.bucket * (e.shiftKey ? 10 : 1);
    const at = which === "from" ? cur.from : cur.to;
    let t: number | null = null;
    if (e.key === "ArrowLeft" || e.key === "ArrowDown") t = at - step;
    else if (e.key === "ArrowRight" || e.key === "ArrowUp") t = at + step;
    else if (e.key === "Home") t = lo();
    else if (e.key === "End") t = hi();
    if (t === null) return;
    e.preventDefault();
    commit(moveHandle(cur, which, t, lo(), hi(), props.bucket));
  };

  const label = (t: number) => bucketTime(t, props.bucket);
  const handle = (which: "from" | "to") => {
    const at = () => (which === "from" ? pair().from : pair().to);
    const min = () => (which === "from" ? lo() : pair().from + minSpan(props.bucket));
    const max = () => (which === "from" ? pair().to - minSpan(props.bucket) : hi());
    return (
      <div
        class="scrubber__handle"
        classList={{ "scrubber__handle--drag": drag() !== null }}
        style={{ left: `${which === "from" ? left() : right()}%` }}
        role="slider"
        tabindex={props.disabled ? -1 : 0}
        aria-label={which === "from" ? "Start of the selected time" : "End of the selected time"}
        aria-orientation="horizontal"
        aria-valuemin={min()}
        aria-valuemax={max()}
        aria-valuenow={at()}
        aria-valuetext={label(at())}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove(which)}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onKeyDown={onKeyDown(which)}
      />
    );
  };

  return (
    <div class="scrubber" classList={{ "scrubber--off": props.disabled === true }}>
      {/* Always there, so the strip does not move down when a range is picked. */}
      <div class="scrubber__picked">
        <Show when={props.value !== null}>
          {label(pair().from)} to {props.value?.to === null ? "now" : label(pair().to)}
        </Show>
      </div>
      <div class="scrubber__track" ref={track}>
        <svg class="scrubber__area" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
          <path d={path()} />
        </svg>
        <div class="scrubber__dim" style={{ left: "0", width: `${left()}%` }} />
        <div class="scrubber__dim" style={{ right: "0", width: `${100 - right()}%` }} />
        <div class="scrubber__window" style={{ left: `${left()}%`, width: `${Math.max(0, right() - left())}%` }} />
        <Show when={props.value !== null}>
          <div
            class="scrubber__grip"
            classList={{ "scrubber__grip--drag": drag() !== null }}
            style={{ left: `${left()}%`, width: `${Math.max(0, right() - left())}%` }}
            role="slider"
            tabindex={props.disabled ? -1 : 0}
            aria-label="Move the selected time"
            aria-orientation="horizontal"
            aria-valuemin={lo()}
            aria-valuemax={hi()}
            aria-valuenow={pair().from}
            aria-valuetext={`${label(pair().from)} to ${props.value?.to === null ? "now" : label(pair().to)}`}
            onPointerDown={onGripDown}
            onPointerMove={onGripMove}
            onPointerUp={onGripUp}
            onPointerCancel={onGripUp}
            onKeyDown={onGripKey}
          />
        </Show>
        {handle("from")}
        {handle("to")}
      </div>
      <div class="scrubber__foot">
        <span>{label(lo())}</span>
        <Show
          when={props.value !== null}
          fallback={<span class="scrubber__hint">Drag the handles to look at part of this range. Drag the middle to move it.</span>}
        >
          <button type="button" class="text-btn" onClick={() => props.onChange(null)}>
            Show whole range
          </button>
        </Show>
        <span>{label(hi())}</span>
      </div>
    </div>
  );
}
