// The message on screen, as a Solid signal. Kept apart from toastText.ts so that its rules stay
// testable under Node.
import { createSignal } from "solid-js";
import { createCountdown } from "./countdown.ts";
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

const countdown = createCountdown(() => setToast(null), 2000);
/** Its time does not pass while it is pointed at or has the keyboard. */
export const { hold: holdToast, release: releaseToast } = countdown;

export function dismissToast() {
  countdown.stop();
  setToast(null);
}

/** Show `message`, replacing any toast already up, and dismiss it after a while. */
export function showToast(message: string, tone: ToastTone = "info", action?: ToastAction) {
  countdown.start(toastDuration(tone, action !== undefined));
  // A new object every time, so a repeat of the same text still shows again.
  setToast({ message, tone, action });
}
