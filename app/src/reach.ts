import { createSignal } from "solid-js";

/**
 * How many rows of a long list are built, which grows as the list is scrolled. `row` finds one of
 * them, for its height, and `onScroll` is for the element that scrolls.
 */
export function createReach(batch: number, row: string) {
  const [built, setBuilt] = createSignal(batch);
  const onScroll = (e: { currentTarget: HTMLElement }) => {
    const { scrollTop, clientHeight } = e.currentTarget;
    const height = e.currentTarget.querySelector<HTMLElement>(row)?.offsetHeight || 30;
    setBuilt(Math.ceil((scrollTop + 2 * clientHeight) / height / batch) * batch);
  };
  return { built, onScroll };
}
