import { Show } from "solid-js";
import { CloseIcon } from "./icons";
import { dismissToast, toast } from "./toastStore";

/** What just happened, for a few seconds, with a way back where there is one. */
export default function Message() {
  return (
    <Show when={toast()} keyed>
      {(t) => (
        <div class="message" classList={{ "message--error": t.tone === "error" }} role={t.tone === "error" ? "alert" : "status"}>
          <span class="message__text">{t.message}</span>
          <Show when={t.action}>
            {(a) => (
              <button
                type="button"
                class="message__action"
                onClick={() => {
                  dismissToast();
                  a().run();
                }}
              >
                {a().label}
              </button>
            )}
          </Show>
          <button type="button" class="message__close" aria-label="Dismiss" onClick={dismissToast}>
            <CloseIcon size={18} />
          </button>
        </div>
      )}
    </Show>
  );
}
