import { createSignal, onCleanup, type JSX } from "solid-js";

/**
 * Whether the user is at an element, with the pointer or the keyboard focus. Rows must not move
 * then, or one slips away just as it is clicked. `handlers` are spread on the element.
 *
 * With `restMs` a pointer that has not moved for so long no longer counts. A long list fills most of
 * the window, and a pointer that was left on it would hold it for good.
 */
export function createAttention<T extends HTMLElement>(restMs = Infinity) {
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);
  let resting: ReturnType<typeof setTimeout> | undefined;
  onCleanup(() => clearTimeout(resting));
  const point = (on: boolean) => {
    clearTimeout(resting);
    setPointed(on);
    if (on && restMs < Infinity) resting = setTimeout(() => setPointed(false), restMs);
  };
  const handlers: JSX.HTMLAttributes<T> = {
    onPointerEnter: () => point(true),
    onPointerMove: restMs < Infinity ? () => point(true) : undefined,
    onPointerLeave: () => point(false),
    // Keyboard focus only: a click also focuses, and must not hold for good.
    onFocusIn: (e) => setFocused(e.target.matches(":focus-visible")),
    onFocusOut: (e) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocused(false);
    },
  };
  return { there: () => pointed() || focused(), handlers };
}
