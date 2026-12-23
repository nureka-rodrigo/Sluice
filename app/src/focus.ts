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
