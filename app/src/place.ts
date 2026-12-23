// Where the user is: the screen, what is open on the bank, and what they are looking for.
import { batch, createSignal } from "solid-js";
import { list } from "./historyStore";
import { lockdown } from "./limitsStore";
import { changeLook, look } from "./look/lookStore";

export type Screen = "now" | "history" | "connections" | "limits" | "log" | "settings";

export const [screen, setScreen] = createSignal<Screen>("now");
/** What was typed into Find. It narrows the screen. */
export const [query, setQuery] = createSignal("");
/** Find is in use, whether or not anything was typed yet. */
export const [finding, setFinding] = createSignal(false);
/** The settings for how Sluice looks lie over the bank. */
export const [lookOpen, setLookOpen] = createSignal(false);

/** The app whose page lies over the bank. */
const [opened, setOpened] = createSignal<{ app: string; name: string } | null>(null);
export { opened };
/** What the focus goes back to. */
let opener: HTMLElement | null = null;

/** Turns the bank into the page of an app. The row of all the small ones has none. */
export function openApp(app: string, name: string): void {
  if (app === "" || opened()?.app === app) return;
  // From one page to the next, the way back is still to where the first was opened.
  if (opened() === null) opener = document.activeElement as HTMLElement | null;
  batch(() => {
    // It would lie over the page.
    setLookOpen(false);
    setOpened({ app, name });
  });
}

export function closeApp(): void {
  if (opened() === null) return;
  setOpened(null);
  opener?.focus({ preventScroll: true });
}

/** Puts the keyboard into Find. With only icons on the bank this is what brings the field. */
export function startFind(): void {
  // The field is on the bank, under whatever lies there.
  setLookOpen(false);
  closeApp();
  setFinding(true);
  document.querySelector<HTMLInputElement>(".find input")?.select();
}

/** Whether something lies over the bank. All that is under it has to be `inert`. */
export const covered = () => lookOpen() || opened() !== null;

/** Whether the bank is a list of apps, which are known by their icons. */
const listsApps = () => screen() === "now" || (screen() === "history" && list() === "apps");

/** Whether the bank can fold. A cut-off that did not reach the firewall needs words and a choice. */
export const folds = () => listsApps() && !(lockdown().chosen === true && lockdown().rules === "off");

/** Whether the bank is a strip of icons. While something is looked for it shows names, and an app's page needs its room. */
export const iconsOnly = () => look().bank === "icons" && folds() && !finding() && query() === "" && opened() === null;

/** Folds the bank into a strip of icons, or unfolds it for good. */
export function fold(icons: boolean): void {
  if (icons) {
    setQuery("");
    setFinding(false);
  }
  changeLook({ bank: icons ? "icons" : "names" });
}

/** Opens a screen. What was looked for on the last one would only hide things on this one. */
export function go(to: Screen): void {
  batch(() => {
    setOpened(null);
    if (to !== screen()) setQuery("");
    setScreen(to);
  });
  // What was clicked may be gone with its screen. The keyboard goes on from the tabs.
  queueMicrotask(() => {
    if (document.activeElement === document.body) document.querySelector<HTMLElement>('.tab[aria-current="page"]')?.focus();
  });
}
