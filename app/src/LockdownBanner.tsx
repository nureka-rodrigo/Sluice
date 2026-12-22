// Says the network is cut off, on every screen, with the way back.
import { Show } from "solid-js";
import { CutIcon } from "./icons";
import { lockdownText } from "./limits";
import { changeLimit, lockdown, pending } from "./limitsStore";

export default function LockdownBanner() {
  const change = (on: boolean) => void changeLimit({ kind: "lockdown", on }, "");
  // Chosen and not in the firewall: it can be tried again or dropped.
  const missing = () => lockdown().chosen === true && lockdown().rules === "off";
  return (
    <Show when={lockdownText(lockdown())}>
      {(text) => (
        <div class="banner" role="status">
          <CutIcon class="banner__icon" size={24} />
          <p class="banner__text">{text()}</p>
          <Show when={missing()}>
            <button type="button" class="banner__action" disabled={pending() !== null} onClick={() => change(true)}>
              Try again
            </button>
          </Show>
          {/* Works with the service stopped too. */}
          <button
            type="button"
            class={missing() ? "banner__action banner__action--next" : "banner__action"}
            disabled={pending() !== null}
            onClick={() => change(false)}
          >
            {missing() ? "Turn off" : "Restore"}
          </button>
        </div>
      )}
    </Show>
  );
}
