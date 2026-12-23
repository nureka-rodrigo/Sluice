import { createSignal, type JSX } from "solid-js";

/**
 * Whether the user is at an element, with the pointer or the keyboard focus. Rows must not move
 * then, or one slips away just as it is clicked. `handlers` are spread on the element.
 */
export function createAttention<T extends HTMLElement>() {
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);
  const handlers: JSX.HTMLAttributes<T> = {
    onPointerEnter: () => setPointed(true),
    onPointerLeave: () => setPointed(false),
    // Keyboard focus only: a click also focuses, and must not hold for good.
    onFocusIn: (e) => setFocused(e.target.matches(":focus-visible")),
    onFocusOut: (e) => {
      if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setFocused(false);
    },
  };
  return { there: () => pointed() || focused(), handlers };
}
