// One app's upload cap, and the times its limits apply. Nothing is sent until a
// button.
import { createEffect, createMemo, createSignal, For, Show, untrack } from "solid-js";
import { backdropClose } from "./backdrop";
import { capTarget, closeCap } from "./capTarget";
import { CAP_PRESETS, capFromField, capFromSlider, capLabel, capRefusal, capToField, limitOf, sliderFromCap } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import ScheduleFields from "./ScheduleFields";
import { rateUnit } from "./rateUnitStore";
import { showToast } from "./toastStore";

/** What the field starts at for an app with no cap. */
const FIRST_CAP = CAP_PRESETS[2];

export default function CapDialog() {
  let dialog!: HTMLDialogElement;
  const backdrop = backdropClose(closeCap);
  const [field, setField] = createSignal("");
  const stored = () => {
    const target = capTarget();
    return target ? (limitOf(limits(), target.app)?.up_bps ?? null) : null;
  };
  const value = () => capFromField(field(), rateUnit());
  const fill = (bps: number) => setField(capToField(bps, rateUnit()));
  const unit = () => (rateUnit() === "bytes" ? "MB/s" : "Mbps");
  const text = (bps: number) => capLabel(bps, rateUnit()).replace("↑ ", "");
  // A change now would be dropped or could not be sent.
  const blocked = () => limits() === null || pending() !== null;

  const rule = () => {
    const target = capTarget();
    return target ? limitOf(limits(), target.app) : undefined;
  };
  // Which app the times are being chosen for. Unset once closed, so the fields
  // are made anew at the next opening.
  const timesFor = createMemo<string | false>((was) => {
    const target = capTarget();
    if (!target) return false;
    // One failed read must not throw away what is being chosen.
    if (limits() === null) return was;
    return rule() ? target.app : false;
  }, false);
  // Each button sends its own half, so say when the other half is dropped.
  let timesEdited = false;
  let capEdited = false;

  createEffect(() => {
    if (capTarget()) {
      // Read once: a later refresh must not overwrite what is being typed.
      untrack(() => fill(stored() ?? FIRST_CAP));
      timesEdited = false;
      capEdited = false;
      if (!dialog.open) dialog.showModal();
    } else if (dialog.open) {
      dialog.close();
    }
  });

  function send(up_bps: number | null) {
    const target = capTarget();
    if (!target) return;
    // Closed first, so it is out of the way of the admin prompt.
    closeCap();
    const change = up_bps === null ? { kind: "uncap" as const, app: target.app } : { kind: "cap" as const, app: target.app, up_bps };
    const dropped = timesEdited;
    void changeLimit(change, target.name).then(() => {
      if (dropped) showToast("The times were not saved. Open the limits again to save them.", "info");
    });
  }

  return (
    <dialog
      class="cap-dialog"
      ref={dialog}
      aria-labelledby="cap-dialog-title"
      onClose={closeCap}
      {...backdrop}
    >
      <div class="cap-dialog__body">
      <h2 class="cap-dialog__title" id="cap-dialog-title">Limits for {capTarget()?.name}</h2>
      <form
        class="cap-dialog__section"
        onSubmit={(e) => {
          e.preventDefault();
          const bps = value();
          if (bps !== null && !blocked()) send(bps);
        }}
      >
        <h3 class="schedule__title">Upload cap</h3>
        <div class="cap-dialog__presets">
          <For each={CAP_PRESETS}>
            {(preset) => (
              <button type="button" class="chip cap__chip" aria-pressed={value() === preset} onClick={() => { capEdited = true; fill(preset); }}>
                {text(preset)}
              </button>
            )}
          </For>
        </div>
        <input
          type="range"
          class="cap-dialog__slider"
          min="0"
          max="1000"
          aria-label="Upload cap"
          aria-valuetext={value() === null ? undefined : text(value()!)}
          value={sliderFromCap(value() ?? 0)}
          onInput={(e) => { capEdited = true; fill(capFromSlider(Number(e.currentTarget.value))); }}
        />
        <label class="cap-dialog__field">
          <span>Cap</span>
          <input
            type="text"
            inputmode="decimal"
            autocomplete="off"
            value={field()}
            aria-invalid={value() === null}
            onInput={(e) => { capEdited = true; setField(e.currentTarget.value); }}
          />
          <span>{unit()}</span>
        </label>
        <p class="cap-dialog__hint" aria-live="polite">
          {capRefusal(field(), rateUnit()) ?? `The lowest cap is ${text(8_000)}.`}
        </p>
        <div class="cap-dialog__actions">
          <Show when={stored() !== null}>
            <button type="button" class="btn btn--danger cap-dialog__remove" disabled={blocked()} onClick={() => send(null)}>
              Remove cap
            </button>
          </Show>
          <button type="button" class="btn" onClick={closeCap}>Cancel</button>
          <button type="submit" class="btn btn--tonal" disabled={value() === null || blocked()}>Set cap</button>
        </div>
      </form>
        <Show when={timesFor()} keyed fallback={<p class="cap-dialog__hint">Block or cap the app to choose its times.</p>}>
          {(app) => (
            <ScheduleFields
              stored={untrack(() => limitOf(limits(), app)?.schedule ?? null)}
              disabled={blocked()}
              onEdited={(edited) => (timesEdited = edited)}
              onSave={(schedule) => {
                const name = capTarget()?.name ?? "";
                const dropped = capEdited;
                closeCap();
                void changeLimit({ kind: "schedule", app, schedule }, name).then(() => {
                  if (dropped) showToast("The cap was not changed. Open the limits again to set it.", "info");
                });
              }}
            />
          )}
        </Show>
      </div>
    </dialog>
  );
}
