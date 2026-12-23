// Who has the keyboard. It must never fall to the page itself, where a key goes nowhere.

const nobody = () => document.activeElement === null || document.activeElement === document.body;

/** Gives the keyboard to `el`, or to the tab of this screen when `el` is gone. */
export function giveFocus(el: HTMLElement | null | undefined): void {
  if (el?.isConnected) el.focus({ preventScroll: true });
  if (nobody()) document.querySelector<HTMLElement>('.tab[aria-current="page"]')?.focus();
}

/**
 * Remembers what has the keyboard. Call what it returns once a change is over: a button that cannot be
 * pressed meanwhile loses it. `instead` gets it when that button is gone.
 */
export function keepFocus(instead?: () => HTMLElement): () => void {
  const had = document.activeElement as HTMLElement | null;
  const none = nobody();
  return () => {
    if (!none && nobody()) giveFocus(had?.isConnected ? had : instead?.());
  };
}

const ROW = '[role="row"], [role="listitem"], li';

/** In a list the arrow keys go up and down, to the same button of the next row that has one. */
export function alongRows(e: KeyboardEvent & { currentTarget: HTMLElement }): void {
  const by = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
  const from = (e.target as Element).closest("button");
  if (by === 0 || from === null || e.altKey || e.ctrlKey || e.shiftKey) return;
  const same = [...e.currentTarget.querySelectorAll<HTMLElement>(`:is(${ROW}) .${from.classList[0]}:enabled`)];
  const next = same[same.indexOf(from) + by];
  if (next === undefined) return;
  e.preventDefault();
  next.focus();
}
