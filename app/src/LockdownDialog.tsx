// The question before every program is cut off.
import { createEffect } from "solid-js";
import { backdropClose } from "./backdrop";
import { changeLimit, confirmLockdown, setConfirmLockdown } from "./limitsStore";

export default function LockdownDialog() {
  let dialog!: HTMLDialogElement;
  const close = () => setConfirmLockdown(false);
  const backdrop = backdropClose(close);
  createEffect(() => {
    if (confirmLockdown()) {
      if (!dialog.open) dialog.showModal();
    } else if (dialog.open) {
      dialog.close();
    }
  });

  return (
    <dialog class="cap-dialog" ref={dialog} aria-labelledby="lockdown-title" onClose={close} {...backdrop}>
      <div class="cap-dialog__body">
        <h2 class="cap-dialog__title" id="lockdown-title">Cut off all network access?</h2>
        <p class="lockdown__text">
          Every program loses the network, remote desktop included, until you restore it here. It stays cut off after a
          restart of Windows. Sluice keeps working.
        </p>
        <div class="cap-dialog__actions">
          {/* Focused first, so a second Enter does not cut anything. */}
          <button type="button" class="btn" autofocus onClick={close}>Cancel</button>
          <button
            type="button"
            class="btn btn--danger"
            onClick={() => {
              // Closed first, so it is out of the way of the admin prompt.
              close();
              void changeLimit({ kind: "lockdown", on: true }, "");
            }}
          >
            Cut off
          </button>
        </div>
      </div>
    </dialog>
  );
}
