import { Show } from "solid-js";
import { createAlertRules } from "./alertRules";
import { alertText, alertTitle, alertWhen } from "./alerts";
import { news, putAway } from "./alertsStore";
import { knowsGates, learnGates } from "./gateHint";
import { canChange, cutOff, limitNow, moveTo } from "./gateStore";
import { limitable } from "./limits";
import { connected } from "./liveStore";
import { go } from "./place";
import type { Alert } from "./types";

/** Above the apps: what the gates are for, until that is known, and then what is new. */
export default function News() {
  return (
    <Show when={connected()}>
      <Show when={knowsGates() || cutOff()} fallback={<Hint />}>
        <Newest />
      </Show>
    </Show>
  );
}

function Hint() {
  return (
    <section class="news" aria-label="How the gates work">
      <p class="news__title">Every app has a gate in the wall</p>
      <p class="news__what">Click it to block the app, or drag it down to cap its uploads.</p>
      <div class="news__acts">
        <button type="button" class="link" onClick={learnGates}>
          Got it
        </button>
      </div>
    </section>
  );
}

/** The newest alert that nobody has looked at yet, with what can be done about it. */
function Newest() {
  const ruleOf = createAlertRules();
  const blocked = (a: Alert) => ruleOf(a)?.blocked === true;
  return (
    <Show when={news()[0]} keyed>
      {(a) => (
        <section class="news" aria-label="Newest alert">
          <p class="news__title">
            {alertTitle(a)} <span class="flow news__when">{alertWhen(a.at)}</span>
          </p>
          <p class="news__what">{alertText(a, ruleOf(a)?.for_new === true && blocked(a))}</p>
          <div class="news__acts">
            <Show when={limitable(a.app) && !blocked(a)}>
              <button
                type="button"
                class="link"
                disabled={!canChange()}
                onClick={() => {
                  putAway(a);
                  void moveTo(a.app, a.name, { ...limitNow(a.app), blocked: true });
                }}
              >
                Block
              </button>
            </Show>
            <button type="button" class="link" onClick={() => putAway(a)}>
              Dismiss
            </button>
            <Show when={news().length > 1}>
              <button type="button" class="link" onClick={() => go("log")}>
                {news().length - 1} more in the log
              </button>
            </Show>
          </div>
        </section>
      )}
    </Show>
  );
}
