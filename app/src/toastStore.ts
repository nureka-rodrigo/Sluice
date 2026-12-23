// The toast on screen, as a Solid signal. Kept apart from toast.ts so the
// pure helpers stay testable under Node.
import { createSignal } from "solid-js";
import { toastDuration, type ToastTone } from "./toastText.ts";

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastMessage {
  message: string;
  tone: ToastTone;
  action?: ToastAction;
}

export const [toast, setToast] = createSignal<ToastMessage | null>(null);

let timer: ReturnType<typeof setTimeout> | undefined;

export function dismissToast() {
  clearTimeout(timer);
  setToast(null);
}

/** Show `message`, replacing any toast already up, and dismiss it after a while. */
export function showToast(message: string, tone: ToastTone = "info", action?: ToastAction) {
  clearTimeout(timer);
  // A new object every time, so a repeat of the same text still shows again.
  setToast({ message, tone, action });
  timer = setTimeout(dismissToast, toastDuration(tone, action !== undefined));
}
