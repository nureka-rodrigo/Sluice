import { Show } from "solid-js";
import { giveFocus } from "./focus";
import { CloseIcon } from "./icons";
import { dismissToast, holdToast, releaseToast, toast } from "./toastStore";

/** What just happened, for a few seconds, with a way back where there is one. */
export default function Message() {
  // Screen readers only tell what changes in a place that was there before, so both are always there.
  return (
    <>
      <div aria-live="polite">
        <Show when={toast()?.tone !== "error"}>
          <Said />
        </Show>
      </div>
      <div aria-live="assertive">
        <Show when={toast()?.tone === "error"}>
          <Said />
        </Show>
      </div>
    </>
  );
}

function Said() {
  return (
    <Show when={toast()} keyed>
      {(t) => {
        let message!: HTMLDivElement;
        // What had the keyboard before it came here.
        let from: HTMLElement | null = null;
        const outside = (e: FocusEvent) => !message.contains(e.relatedTarget as Node | null);
        const close = () => {
          const had = message.contains(document.activeElement);
          dismissToast();
          if (had) giveFocus(from);
        };
        return (
          <div
            class="message"
            classList={{ "message--error": t.tone === "error" }}
            ref={message}
            onPointerEnter={holdToast}
            onPointerLeave={releaseToast}
            onFocusIn={(e) => {
              if (!outside(e)) return;
              from = e.relatedTarget as HTMLElement | null;
              holdToast();
            }}
            onFocusOut={(e) => outside(e) && releaseToast()}
          >
            <span class="message__text">{t.message}</span>
            <Show when={t.action}>
              {(a) => (
                <button
                  type="button"
                  class="message__action"
                  onClick={() => {
                    close();
                    a().run();
                  }}
                >
                  {a().label}
                </button>
              )}
            </Show>
            <button type="button" class="message__close" aria-label="Dismiss" onClick={close}>
              <CloseIcon size={18} />
            </button>
          </div>
        );
      }}
    </Show>
  );
}
