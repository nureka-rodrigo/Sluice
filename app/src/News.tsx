import { Show } from "solid-js";
import { createAlertRules } from "./alertRules";
import { alertText, alertTitle, alertWhen } from "./alerts";
import { news, putAway } from "./alertsStore";
import { canChange, limitNow, moveTo } from "./gateStore";
import { limitable } from "./limits";
import { go } from "./place";
import type { Alert } from "./types";

/** The newest alert that nobody has looked at yet, with what can be done about it. */
export default function News() {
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
