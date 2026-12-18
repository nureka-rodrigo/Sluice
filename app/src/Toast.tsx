import { Show } from "solid-js";
import { dismissToast, toast } from "./toastStore";

/** An M3 snackbar: a short message at the bottom of the window, with a dismiss action. */
export default function Toast() {
  return (
    <Show when={toast()} keyed>
      {(t) => (
        <div class="snackbar" classList={{ "snackbar--error": t.tone === "error" }} role={t.tone === "error" ? "alert" : "status"}>
          <span class="snackbar__text" title={t.message}>
            {t.message}
          </span>
          <button type="button" class="snackbar__action" onClick={dismissToast}>
            Dismiss
          </button>
        </div>
      )}
    </Show>
  );
}
