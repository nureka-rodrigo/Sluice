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

const CONTROL = 'button:enabled, a[href], input:enabled, select:enabled, [tabindex="0"]';
/** Whoever gives the keyboard on by itself has done so by then. */
const SETTLED_MS = 60;

/** From now on, a button that does away with itself, as "Dismiss" does, leaves the keyboard to what is nearest. */
export function watchFocus(): void {
  let had: HTMLElement | null = null;
  let around: HTMLElement[] = [];
  document.addEventListener("focusin", (e) => {
    had = e.target as HTMLElement;
    around = [];
    for (let el = had.parentElement; el !== null && !el.matches(".win, .popup, body"); el = el.parentElement) around.push(el);
  });
  const gone = () => nobody() && had !== null && !had.isConnected;
  const usable = (el: HTMLElement) => el.checkVisibility() && el.closest("[inert]") === null;
  new MutationObserver(() => {
    if (!gone()) return;
    setTimeout(() => {
      if (!gone()) return;
      const near = around.filter((el) => el.isConnected).flatMap((el) => [...el.querySelectorAll<HTMLElement>(CONTROL)].find(usable) ?? []);
      had = null;
      giveFocus(near[0]);
    }, SETTLED_MS);
  }).observe(document.body, { childList: true, subtree: true });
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
