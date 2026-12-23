// Whether the user knows what the gates are for. They are told once, until they say so or move one.
import { createSignal } from "solid-js";

const GATES_KEY = "sluice.knowsGates";

function known(): boolean {
  try {
    return window.localStorage.getItem(GATES_KEY) !== null;
  } catch {
    return false;
  }
}

export const [knowsGates, setKnowsGates] = createSignal(known());

export function learnGates(): void {
  setKnowsGates(true);
  try {
    window.localStorage.setItem(GATES_KEY, "yes");
  } catch {
    // Then it is told once more next time.
  }
}
