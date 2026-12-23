// A gate in the wall. Click it to block or unblock an app, drag its plate down to cap uploads.
import { createSignal, onCleanup, Show } from "solid-js";
import { drop, said, SHUT } from "./gateRules";
import { canChange, cutOff, dragged, gateFor, limitNow, moveTo, setDragged } from "./gateStore";
import { plainName } from "./names";
import { BLOCK_HINT } from "./limits";
import { rateUnit } from "./rateUnitStore";

/** How much further the pointer goes than the plate, so that a cap can be picked with care. */
const REACH = 2.6;
/** Less than this is a click with an unsteady hand. */
const SLACK_PX = 4;

interface Props {
  app: string;
  name: string;
  /** Its plate has fallen because everything is cut off. */
  cut?: boolean;
  /** The element that says what the limit is. */
  describedBy?: string;
}

export default function Gate(props: Props) {
  let opening!: HTMLSpanElement;
  let start: { y: number; depth: number } | null = null;
  // The click that ends a drag is not one.
  let moved = false;

  const view = () => gateFor(props.app, props.cut);
  const mine = () => (dragged()?.app === props.app ? dragged()! : null);
  const depth = () => mine()?.depth ?? view().plate;
  const target = () => (mine() ? drop(mine()!.depth, limitNow(props.app), rateUnit()) : null);
  const [hint, setHint] = createSignal(false);
  const usable = () => canChange() && !cutOff();

  const cancel = () => {
    start = null;
    setDragged(null);
    window.removeEventListener("keydown", escape, true);
  };
  const escape = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    cancel();
  };
  onCleanup(() => {
    if (mine()) setDragged(null);
    window.removeEventListener("keydown", escape, true);
  });

  const down = (e: PointerEvent & { currentTarget: HTMLButtonElement }) => {
    moved = false;
    if (e.button !== 0 || !usable()) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    start = { y: e.clientY, depth: view().plate ?? view().outline ?? 0 };
  };
  const move = (e: PointerEvent) => {
    if (start === null) return;
    const by = e.clientY - start.y;
    if (!moved && Math.abs(by) < SLACK_PX) return;
    if (!moved) window.addEventListener("keydown", escape, true);
    moved = true;
    const depth = start.depth + by / (opening.offsetHeight * REACH);
    setDragged({ app: props.app, depth: Math.min(SHUT, Math.max(0, depth)) });
  };
  const up = () => {
    const to = target();
    const was = start;
    cancel();
    if (was !== null && moved && to !== null) void moveTo(props.app, props.name, to);
  };
  const click = (e: MouseEvent) => {
    // One from the keyboard has no count.
    const drag = moved && e.detail > 0;
    moved = false;
    if (drag || !usable()) return;
    void moveTo(props.app, props.name, { ...limitNow(props.app), blocked: !view().on });
  };

  const name = () => plainName(props.app, props.name);
  return (
    <span class="gate" classList={{ "gate--held": view().held, "gate--loose": mine() !== null }}>
      <span class="gate__opening" ref={opening} />
      <Show when={view().plate !== null || view().outline !== null}>
        <button
          type="button"
          class="gate__handle"
          role="switch"
          aria-checked={view().on || cutOff()}
          aria-disabled={!usable()}
          aria-label={`Block ${name()}`}
          aria-describedby={props.describedBy}
          title={mine() ? undefined : BLOCK_HINT}
          onPointerDown={down}
          onPointerMove={move}
          onPointerUp={up}
          onPointerCancel={cancel}
          onPointerEnter={() => setHint(true)}
          onPointerLeave={() => setHint(false)}
          onClick={click}
        >
          <Show when={depth() !== null}>
            <span class="gate__plate" style={{ "--depth": depth() ?? 0 }} data-near={hint() || undefined} />
          </Show>
          <Show when={mine() === null && view().outline !== null}>
            <span class="gate__outline" classList={{ "gate__outline--broken": view().broken }} style={{ "--depth": view().outline ?? 0 }} />
          </Show>
        </button>
      </Show>
      <Show when={target()}>
        {(to) => (
          <output class="gate__says" aria-live="off">
            {said(limitNow(props.app), to(), rateUnit())}
          </output>
        )}
      </Show>
    </span>
  );
}
