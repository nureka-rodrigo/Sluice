// The country list as a map needs it, and the country this PC is in.
import { invoke } from "@tauri-apps/api/core";
import { createEffect, createSignal, onMount } from "solid-js";
import { countryList } from "../listsStore";

const [home, setHome] = createSignal<string | null>(null);
/** As it is set in Windows. `null` where it is not. */
export { home };
let asked = false;

/** What was downloaded before, read once it is `wanted`. `missing` is only true once it is known that there is none. */
export function createCountries(wanted: () => boolean = () => true) {
  const [looked, setLooked] = createSignal(false);
  const state = countryList.state;
  onMount(async () => {
    if (!asked) {
      asked = true;
      invoke<string | null>("home_country").then(setHome, () => (asked = false));
    }
    await countryList.stamp();
    setLooked(true);
  });
  createEffect(() => looked() && state().at !== null && wanted() && void countryList.load());
  return {
    data: () => state().data,
    /** It was downloaded, whether or not it is read yet. */
    here: () => looked() && state().at !== null && (state().data !== null || state().error === null),
    missing: () => looked() && state().data === null && (state().at === null || state().error !== null || state().busy),
  };
}
