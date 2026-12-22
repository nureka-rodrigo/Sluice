// The update check as Solid signals, and the Tauri and browser calls around it.
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { createSignal } from "solid-js";
import { showToast } from "./toastStore.ts";
import { checkForUpdate, oneAtATime, readAutoCheck, saveAutoCheck, type UpdateCheck, type UpdateResult } from "./update.ts";

function storage(): Storage | undefined {
  try {
    return window.localStorage;
  } catch {
    return undefined;
  }
}

/** Whether to check as Sluice opens. Off until the user switches it on. */
export const [autoCheck, setAutoCheckSignal] = createSignal(readAutoCheck(storage()));
/** This app's version, or `null` until it has been read. */
export const [appVersion, setAppVersion] = createSignal<string | null>(null);
/** The last check, as Settings shows it. `null` until there has been one. */
export const [updateCheck, setUpdateCheck] = createSignal<UpdateCheck | null>(null);

export function chooseAutoCheck(on: boolean): void {
  setAutoCheckSignal(on);
  saveAutoCheck(storage(), on);
}

export async function loadVersion(): Promise<string> {
  const version = await getVersion();
  setAppVersion(version);
  return version;
}

const ask = oneAtATime(async (): Promise<UpdateResult> => {
  try {
    return await checkForUpdate(await loadVersion(), (url, init) => fetch(url, init));
  } catch {
    return { state: "failed" };
  }
});

/** The check behind the button. */
export async function checkNow(): Promise<void> {
  setUpdateCheck({ state: "checking" });
  setUpdateCheck(await ask());
}

/**
 * The check made as Sluice opens, once per run of the program. Returns the newer version to offer.
 * Only that is worth telling: anything else stays silent. A window opened again gets the same offer.
 */
export async function checkOnOpen(): Promise<string | null> {
  const claim = await invoke<{ first: boolean; offer: string | null }>("claim_open_check");
  let offer = claim.offer;
  if (claim.first) {
    const result = await ask();
    offer = result.state === "available" ? result.version : null;
    await invoke("open_check_done", { offer, failed: result.state === "failed" });
  }
  if (offer) setUpdateCheck({ state: "available", version: offer });
  return offer;
}

/** "Not now": a window opened again does not offer it either. */
export function putOfferAway(): void {
  invoke("open_check_done", { offer: null, failed: false }).catch(() => {});
}

export function openReleasePage(version: string): void {
  invoke("open_release_page", { version }).catch(() => showToast("Could not open the browser.", "error"));
}
