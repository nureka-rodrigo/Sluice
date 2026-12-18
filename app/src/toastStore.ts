// The toast on screen, as a Solid signal. Kept apart from toast.ts so the
// pure helpers stay testable under Node.
import { createSignal } from "solid-js";
import { toastDuration, type ToastTone } from "./toastText.ts";

export interface ToastMessage {
  message: string;
  tone: ToastTone;
}

export const [toast, setToast] = createSignal<ToastMessage | null>(null);

let timer: ReturnType<typeof setTimeout> | undefined;

export function dismissToast() {
  clearTimeout(timer);
  setToast(null);
}

/** Show `message`, replacing any toast already up, and dismiss it after a while. */
export function showToast(message: string, tone: ToastTone = "info") {
  clearTimeout(timer);
  // A new object every time, so a repeat of the same text still shows again.
  setToast({ message, tone });
  timer = setTimeout(dismissToast, toastDuration(tone));
}
