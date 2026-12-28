// The service that does the measuring: how it is, and what can be done with it.
import { createSignal, For, Show } from "solid-js";
import { keepFocus } from "./focus";
import { ServiceIcon } from "./icons";
import { STOPPED_NOTE } from "./limits";
import { hasRules } from "./limitsStore";
import { PLATFORM } from "./platform";
import Question from "./Question";
import { act, busy, last, service, serviceNote } from "./serviceStore";
import { actionLabel, elevatedAction, resultText, serviceCard, uninstallText, type ServiceAction } from "./settings";
import { Pane, Sign } from "./Split";
import type { ElevatedAction } from "./types";

export default function ServicePane() {
  let state!: HTMLParagraphElement;
  const [ask, setAsk] = createSignal(false);
  const [wipe, setWipe] = createSignal(false);
  const card = () => serviceCard(service());
  /** What it needs, with a button of its own. The same is not offered twice. */
  const needs = () => serviceNote()?.action ?? null;
  const actions = () => card().actions.filter((a) => elevatedAction(a, false) !== needs()?.kind);
  // The button may not be there any more once it is done.
  const run = (action: ElevatedAction, shown: ServiceAction) => void act(action, shown, keepFocus(() => state));
  const press = (a: ServiceAction) => {
    if (a !== "uninstall") return run(elevatedAction(a, false), a);
    setWipe(false);
    setAsk(true);
  };
  /** How the last run ended. Setting up and starting say it in the note. */
  const ended = () => {
    const l = last();
    return l && l.action !== "setup" && l.action !== "start" ? resultText(l.action, l.result) : null;
  };

  return (
    <Pane title="The service" setting="service">
      <Sign icon={ServiceIcon} name="The service" says={card().label} />
      <p class="service" ref={state} role="status" tabindex={-1}>
        <i class="service__mark" classList={{ "service__mark--on": service() === "running" }} aria-hidden="true" />
        {card().label}
      </p>
      <p class="note">{serviceNote()?.text ?? "It measures the traffic of every app, also while this window is closed."}</p>
      <Show when={needs()}>
        {(n) => (
          <button type="button" class="do do--main" disabled={busy() !== null} onClick={() => run(elevatedAction(n().kind, false), n().kind)}>
            {n().label}
          </button>
        )}
      </Show>
      <Show when={actions().length > 0}>
        <div class="service__acts">
          <For each={actions()}>
            {(a) => (
              <button type="button" class="do" aria-haspopup={a === "uninstall" ? "dialog" : undefined} disabled={busy() !== null} onClick={() => press(a)}>
                {actionLabel(a)}
              </button>
            )}
          </For>
        </div>
      </Show>
      <p class="service__ended" role="status">{busy() !== null ? PLATFORM.waiting : ended()}</p>
      <Show when={hasRules()}>
        <p class="note">{STOPPED_NOTE}</p>
      </Show>
      <Question open={ask()} title="Uninstall the service?" yes="Uninstall" onYes={() => run(elevatedAction("uninstall", wipe()), "uninstall")} onClose={() => setAsk(false)}>
        <p>{uninstallText(hasRules())}</p>
        <label class="tick">
          <input type="checkbox" checked={wipe()} onChange={(e) => setWipe(e.currentTarget.checked)} />
          Also delete my history
        </label>
      </Question>
    </Pane>
  );
}
