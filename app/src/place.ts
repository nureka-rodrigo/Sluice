// Where the user is: the screen, what is open on the bank, and what they are looking for.
import { createSignal } from "solid-js";
import { lockdown } from "./limitsStore";
import { changeLook, look } from "./look/lookStore";

export type Screen = "now" | "history" | "connections" | "limits" | "log" | "settings";

export const [screen, setScreen] = createSignal<Screen>("now");
/** What was typed into Find. It narrows the screen. */
export const [query, setQuery] = createSignal("");
/** Find is in use, whether or not anything was typed yet. */
export const [finding, setFinding] = createSignal(false);
/** The settings for how Sluice looks lie over the bank. What they cover has to be `inert`. */
export const [lookOpen, setLookOpen] = createSignal(false);

/** The screens whose bank is a list of apps, which can be a strip of icons. */
const LISTS_APPS: Screen[] = ["now"];

/** Whether the bank can fold. A cut-off that did not reach the firewall needs words and a choice. */
export const folds = () => LISTS_APPS.includes(screen()) && !(lockdown().chosen === true && lockdown().rules === "off");

/** Whether the bank is a strip of icons. While something is looked for it shows names. */
export const iconsOnly = () => look().bank === "icons" && folds() && !finding() && query() === "";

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
  if (to !== screen()) setQuery("");
  setScreen(to);
}
