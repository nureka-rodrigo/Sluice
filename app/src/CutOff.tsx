// Cutting every program off, and the way back. Works with the service stopped too.
import { createMemo, Show, type JSX } from "solid-js";
import { BlockIcon } from "./icons";
import { lockdownText } from "./limits";
import { changeLimit, confirmLockdown, limits, lockdown, pending, setConfirmLockdown } from "./limitsStore";
import { covered, iconsOnly } from "./place";
import { PLATFORM } from "./platform";
import Question from "./Question";
import { service } from "./serviceStore";

const cut = (on: boolean) => void changeLimit({ kind: "lockdown", on }, "");

// Chosen and not in the firewall: it can be tried again or dropped.
const missing = () => lockdown().chosen === true && lockdown().rules === "off";

/** That everything is cut off, on the screens that do not have it on their bank. */
export function CutOffStrip() {
  return (
    <Show when={lockdownText(lockdown())}>
      {(said) => (
        <div class="strip" role="status">
          <p>{said()}</p>
          <Show when={missing()}>
            <button type="button" class="do do--gate" disabled={pending() !== null} onClick={() => cut(true)}>
              Try again
            </button>
          </Show>
          <button type="button" class="do" classList={{ "do--gate": !missing() }} disabled={pending() !== null} onClick={() => cut(false)}>
            {missing() ? "Turn off" : "Let traffic through"}
          </button>
        </div>
      )}
    </Show>
  );
}

export default function CutOff() {
  const said = createMemo(() => lockdownText(lockdown()));
  return (
    <div class="cutoff onland" inert={covered()}>
      <Show
        when={said()}
        fallback={
          <Show when={service() !== "not_installed"}>
            <button
              type="button"
              class="do do--limit cutoff__all"
              title={iconsOnly() ? "Cut everything off" : undefined}
              aria-haspopup="dialog"
              disabled={limits() === null || pending() !== null}
              onClick={() => setConfirmLockdown(true)}
            >
              <Words>Cut everything off</Words>
            </button>
          </Show>
        }
      >
        <p class="cutoff__said" role="status">{said()}</p>
        <Show when={missing()}>
          <button type="button" class="do do--gate" disabled={pending() !== null} onClick={() => cut(true)}>
            Try again
          </button>
        </Show>
        <button
          type="button"
          class="do cutoff__all"
          classList={{ "do--gate": !missing() }}
          title={iconsOnly() ? "Let traffic through" : undefined}
          disabled={pending() !== null}
          onClick={() => cut(false)}
        >
          <Words>{missing() ? "Turn off" : "Let traffic through"}</Words>
        </button>
      </Show>
    </div>
  );
}

/** What a button says, as an icon when there is no room for words. */
function Words(props: { children: JSX.Element }) {
  return (
    <>
      <Show when={iconsOnly()}>
        <BlockIcon size={20} />
      </Show>
      <span classList={{ unseen: iconsOnly() }}>{props.children}</span>
    </>
  );
}

export function CutOffQuestion() {
  return (
    <Question
      open={confirmLockdown()}
      title="Cut everything off?"
      yes="Cut everything off"
      gate
      onYes={() => cut(true)}
      onClose={() => setConfirmLockdown(false)}
    >
      <p>
        Every program loses the network, remote desktop included, until you restore it here. It stays cut off after{" "}
        {PLATFORM.restart}. Sluice keeps working.
      </p>
    </Question>
  );
}
