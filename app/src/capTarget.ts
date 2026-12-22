// Which app the cap dialog is about. Held apart from the lists, so a row that
// moves while the dialog is open cannot change which app it edits.
import { createSignal } from "solid-js";

export const [capTarget, setCapTarget] = createSignal<{ app: string; name: string } | null>(null);

export const openCap = (app: string, name: string): void => void setCapTarget({ app, name });
export const closeCap = (): void => void setCapTarget(null);
