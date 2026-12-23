// The gate on an app's page, seen from the front and large enough to set a cap with. Uploads flow
// through the upper part of its opening and downloads below them, so it shows what a cap holds back.
import { For } from "solid-js";
import { depthAt, placeOf, UPLOADS } from "./opening";

interface Props {
  /** How far down the plate is, 0 to 1. */
  depth: number;
  /** The plate holds something back. */
  held: boolean;
  /** That is not in effect: not saved yet, waiting for its time, or not working. */
  pending: boolean;
  marks: { depth: number; text: string }[];
  /** What the plate stands for, in words. */
  says: string;
  /** The plate was taken hold of, or got the keyboard. */
  onTake: () => void;
  onPull: (depth: number) => void;
  /** `n` stops further down, or up when it is less than 0. */
  onStep: (n: number) => void;
}

const STEPS: Record<string, number> = { ArrowUp: -1, ArrowRight: -1, ArrowDown: 1, ArrowLeft: 1, PageUp: -3, PageDown: 3, End: -100, Home: 100 };

export default function TallGate(props: Props) {
  let opening!: HTMLDivElement;
  // Where on the plate it is held, below its lower edge. `null` while it is not.
  let grip: number | null = null;

  const at = (e: PointerEvent) => {
    const box = opening.getBoundingClientRect();
    return (e.clientY - box.top) / box.height;
  };
  const down = (e: PointerEvent & { currentTarget: HTMLElement }) => {
    if (e.button !== 0) return;
    props.onTake();
    const target = e.target as Element;
    const mark = target.closest<HTMLElement>("[data-depth]");
    if (mark) {
      props.onPull(Number(mark.dataset.depth));
      return;
    }
    e.currentTarget.setPointerCapture(e.pointerId);
    // The plate moves with the pointer. Beside it, it comes to the pointer.
    grip = target.closest(".tall__plate") ? at(e) - placeOf(props.depth) : 0;
    move(e);
  };
  const move = (e: PointerEvent) => {
    if (grip !== null) props.onPull(depthAt(at(e) - grip));
  };
  const key = (e: KeyboardEvent) => {
    if (!(e.key in STEPS)) return;
    e.preventDefault();
    props.onStep(STEPS[e.key]);
  };

  return (
    <div
      class="tall"
      classList={{ "tall--held": props.held, "tall--pending": props.pending }}
      role="slider"
      tabindex={0}
      aria-label="Limit"
      aria-orientation="vertical"
      aria-valuemin={0}
      aria-valuemax={100}
      // Up is more, and lets more through.
      aria-valuenow={Math.round(100 * (1 - props.depth))}
      aria-valuetext={props.says}
      onFocus={() => props.onTake()}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={() => (grip = null)}
      onPointerCancel={() => (grip = null)}
      onKeyDown={key}
    >
      <div class="tall__frame">
        <div class="tall__opening" ref={opening} style={{ "--uploads": UPLOADS }}>
          <span class="tall__up">Uploads</span>
          <span class="tall__down">Downloads</span>
        </div>
        <div class="tall__plate" style={{ "--depth": placeOf(props.depth) }} />
      </div>
      <div class="tall__marks" aria-hidden="true">
        <For each={props.marks}>
          {(m) => (
            <span class="tall__mark" classList={{ "tall__mark--on": Math.abs(m.depth - props.depth) < 0.001 }} data-depth={m.depth} style={{ "--at": placeOf(m.depth) }}>
              {m.text}
            </span>
          )}
        </For>
      </div>
    </div>
  );
}
