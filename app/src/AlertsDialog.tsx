// Every alert, opened by the bell.
import { createEffect, Show } from "solid-js";
import AlertList from "./AlertList";
import { alerts, alertsOpen, clearAlerts, setAlertsOpen } from "./alertsStore";
import { backdropClose } from "./backdrop";
import { CloseIcon } from "./icons";

export default function AlertsDialog() {
  let dialog!: HTMLDialogElement;
  const backdrop = backdropClose(() => dialog.close());
  createEffect(() => {
    if (alertsOpen() && !dialog.open) dialog.showModal();
  });
  return (
    <dialog
      class="alerts-dialog"
      ref={dialog}
      aria-labelledby="alerts-dialog-title"
      onClose={() => setAlertsOpen(false)}
      {...backdrop}
    >
      <div class="alerts-dialog__body">
        <div class="panel__head">
          <h2 id="alerts-dialog-title" class="panel__title">Alerts</h2>
          <Show when={alerts().length > 0}>
            <button type="button" class="text-btn" onClick={() => void clearAlerts()}>Clear all</button>
          </Show>
          {/* Focused first, so a second Enter on the bell does not clear anything. */}
          <button
            type="button"
            class="icon-btn icon-btn--small"
            aria-label="Close"
            autofocus
            onClick={() => dialog.close()}
          >
            <CloseIcon size={20} />
          </button>
        </div>
        {/* Built only while open: there can be hundreds. */}
        <Show when={alertsOpen()}>
          <Show when={alerts().length > 0} fallback={<p class="panel__empty">No alerts.</p>}>
            <AlertList alerts={alerts()} beforeBlock={() => dialog.close()} />
          </Show>
        </Show>
      </div>
    </dialog>
  );
}
