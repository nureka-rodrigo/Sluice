// The upload cap chip of one app. It opens the cap dialog.
import { Show } from "solid-js";
import { openCap } from "./capTarget";
import { capLabel, limitable, limitOf } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import { rateUnit } from "./rateUnitStore";
import { STUCK_NOTE, waitingText } from "./schedule";

interface Props {
  app: string;
  name: string;
  connected: boolean;
  /** Just the chip, where there is no room to say a cap is off. */
  compact?: boolean;
}

export default function CapChip(props: Props) {
  const rule = () => limitOf(limits(), props.app);
  const cap = () => rule()?.up_bps ?? null;
  const waiting = () => cap() !== null && rule()?.waiting === true && !rule()?.cap_active;
  const stuck = () => cap() !== null && rule()?.waiting === true && rule()?.cap_active === true;
  // A stored cap that is not in effect never looks like one that is.
  const off = () => cap() !== null && !waiting() && rule()?.cap_active !== true;
  const times = () => {
    const schedule = rule()?.schedule;
    return waiting() && schedule ? waitingText(schedule) : undefined;
  };
  const note = () => times() ?? (off() ? "Cap is not in effect" : stuck() ? STUCK_NOTE : undefined);
  const disabled = () => !props.connected || limits() === null || pending() !== null;
  const label = () => capLabel(cap(), rateUnit());

  return (
    <Show when={limitable(props.app)}>
      <div class="cap">
        <button
          type="button"
          class="chip cap__chip"
          classList={{
            "cap__chip--on": cap() !== null && !off() && !waiting(),
            "cap__chip--off": off(),
            "cap__chip--waiting": waiting(),
          }}
          aria-label={`Upload cap for ${props.name}: ${label()}${note() ? `. ${note()}` : ""}`}
          aria-haspopup="dialog"
          title={note()}
          disabled={disabled()}
          onClick={() => openCap(props.app, props.name)}
        >
          {label()}
        </button>
        <Show when={!props.compact && off()}>
          <span class="block__off">Cap is not in effect</span>
          <button
            type="button"
            class="text-btn block__remove"
            disabled={disabled()}
            onClick={() => void changeLimit({ kind: "uncap", app: props.app }, props.name)}
          >
            Remove
          </button>
        </Show>
      </div>
    </Show>
  );
}
