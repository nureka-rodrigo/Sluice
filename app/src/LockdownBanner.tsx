// Says the network is cut off, on every screen, with the way back.
import { Show } from "solid-js";
import { CutIcon } from "./icons";
import { lockdownText } from "./limits";
import { changeLimit, limits, lockdown, pending } from "./limitsStore";

export default function LockdownBanner() {
  return (
    <Show when={lockdownText(lockdown())}>
      {(text) => (
        <div class="banner" role="status">
          <CutIcon class="banner__icon" size={24} />
          <p class="banner__text">{text()}</p>
          <button
            type="button"
            class="banner__action"
            disabled={limits() === null || pending() !== null}
            onClick={() => void changeLimit({ kind: "lockdown", on: false }, "")}
          >
            Restore
          </button>
        </div>
      )}
    </Show>
  );
}
