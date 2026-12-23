// Where the user is: the screen, what is open on the bank, and what they are looking for.
import { batch, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { CALL_KEY, parseCall } from "./call";
import { giveFocus } from "./focus";
import { list } from "./historyStore";
import { lockdown } from "./limitsStore";
import { changeLook, look } from "./look/lookStore";
import { hasSigns, type Screen } from "./screens";
import { SETTINGS, type SettingId } from "./settingList";

export type { Screen };

export const [screen, setScreen] = createSignal<Screen>("now");
/** What was typed into Find. It narrows the screen. */
export const [query, setQuery] = createSignal("");
/** Find is in use, whether or not anything was typed yet. */
export const [finding, setFinding] = createSignal(false);
/** The folded bank is open for as long as something on it is in use. */
const [visiting, setVisiting] = createSignal(false);
/** The icon that opened it, which gets the keyboard back. */
let sign: HTMLElement | null = null;
/** The settings for how Sluice looks lie over the bank. */
export const [lookOpen, setLookOpen] = createSignal(false);

/** The app whose page lies over the bank. */
const [opened, setOpened] = createSignal<{ app: string; name: string } | null>(null);
export { opened };
/** What the focus goes back to. */
let opener: HTMLElement | null = null;

/** The apps that the bank lists by itself. Find has no need to offer them once more. */
export const [listed, setListed] = createSignal<ReadonlySet<string>>(new Set());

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
  giveFocus(opener);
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

/** Whether the bank can fold. A cut-off that did not reach the firewall needs words and a choice. */
export const folds = () => hasSigns(screen(), list()) && !(lockdown().chosen === true && lockdown().rules === "off");

/** Whether the bank is a strip of icons. It opens while something is looked for or used on it, and for an app's page. */
export const iconsOnly = () => look().bank === "icons" && folds() && !finding() && !visiting() && query() === "" && opened() === null;

/** Folds the bank into a strip of icons, or unfolds it for good. */
export function fold(icons: boolean): void {
  if (icons) {
    setQuery("");
    setFinding(false);
  }
  setVisiting(false);
  changeLook({ bank: icons ? "icons" : "names" });
}

/** Opens the folded bank at what the icon `from` stands for, which comes right after it. */
export function visit(from: HTMLElement): void {
  sign = from;
  setVisiting(true);
  pointOut(from.closest<HTMLElement>(".pane")!, from);
}

/** Folds the bank again once what it was opened for is over. */
export function watchBank(): void {
  createEffect(() => {
    if (!finding() && !visiting()) return;
    // A click elsewhere, when it has landed, as the bank may move what was clicked, or the keyboard going there.
    const elsewhere = (e: Event) => {
      if (e.type === "focusin" && !(e.target as Element).matches(":focus-visible")) return;
      // The path, as what was clicked may be gone by now.
      const on = (places: string) => e.composedPath().some((n) => n instanceof Element && n.matches(places));
      if (!on(".onland")) setVisiting(false);
      if (!on(".onland, .lane, .limits")) setFinding(false);
    };
    const escape = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || !visiting() || covered() || document.querySelector("dialog[open]")) return;
      setVisiting(false);
      if (iconsOnly()) giveFocus(sign);
    };
    // Not before the click that led here is over.
    const begin = setTimeout(() => {
      window.addEventListener("click", elsewhere);
      window.addEventListener("focusin", elsewhere);
      window.addEventListener("keydown", escape);
    });
    onCleanup(() => {
      clearTimeout(begin);
      window.removeEventListener("click", elsewhere);
      window.removeEventListener("focusin", elsewhere);
      window.removeEventListener("keydown", escape);
    });
  });
}

/** Opens a screen. What was looked for on the last one would only hide things on this one. */
export function go(to: Screen): void {
  batch(() => {
    setOpened(null);
    setVisiting(false);
    if (to !== screen()) setQuery("");
    setScreen(to);
  });
  // What was clicked may be gone with its screen.
  queueMicrotask(() => giveFocus(null));
}

/** Shows the apps that the popup next to the clock asks for, now or later. */
export function answerCalls(): void {
  const answer = () => {
    let called = null;
    try {
      called = parseCall(localStorage.getItem(CALL_KEY), Date.now());
      localStorage.removeItem(CALL_KEY);
    } catch {
      // Nobody can call then.
    }
    if (called === null) return;
    go("now");
    openApp(called.app, called.name);
  };
  const heard = (e: StorageEvent) => e.key === CALL_KEY && e.newValue !== null && answer();
  onMount(() => {
    answer();
    window.addEventListener("storage", heard);
  });
  onCleanup(() => window.removeEventListener("storage", heard));
}

const POINTED_MS = 1800;
const CONTROLS = "input:not(:disabled), select:not(:disabled)";

/** Gives the keyboard to `place`, or to the first control in it that comes after `after`, and points it out. */
function pointOut(place: HTMLElement, after?: HTMLElement): void {
  place.scrollIntoView({ block: "center" });
  // Not sideways, where a bank that is still opening has more than it shows.
  place.closest(".split__bank")?.scrollTo({ left: 0 });
  // One in a dialog that is closed cannot take the keyboard.
  const controls = [...place.querySelectorAll<HTMLElement>(CONTROLS)].filter(
    (c) => c.checkVisibility() && !(after && after.compareDocumentPosition(c) & Node.DOCUMENT_POSITION_PRECEDING),
  );
  const control = controls.find((c) => c.matches("[type=radio]:checked")) ?? controls[0];
  // Never to a button: what led here may be a key that is still down.
  if (!control) place.tabIndex = -1;
  (control ?? place).focus({ preventScroll: true });
  place.classList.add("pointed");
  setTimeout(() => place.classList.remove("pointed"), POINTED_MS);
}

/** Goes to where a setting is, and points it out. */
export function showSetting(id: SettingId): void {
  const { where } = SETTINGS[id];
  setQuery("");
  setFinding(false);
  if (where === "look") {
    // The way back from there is to the button that opens it.
    document.querySelector<HTMLElement>(".bar__look")?.focus();
    setLookOpen(true);
  } else {
    setLookOpen(false);
    go(where);
  }
  queueMicrotask(() => {
    const place = document.querySelector<HTMLElement>(`[data-setting="${id}"]`);
    const icon = place?.querySelector<HTMLElement>(".sign");
    if (icon && iconsOnly()) visit(icon);
    else if (place) pointOut(place);
  });
}
