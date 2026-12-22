// Alerts as rows with what can be done about each.
import { For, Show } from "solid-js";
import { alertText, alertTitle, alertWhen } from "./alerts";
import { ignoreAlert, muteApp } from "./alertsStore";
import { UpIcon, WarningIcon } from "./icons";
import { limitable, limitOf } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import type { Alert } from "./types";

export default function AlertList(props: { alerts: Alert[] }) {
  return (
    <ul class="alerts">
      <For each={props.alerts}>
        {(a) => (
          <li class="alert">
            <span class={`chip-icon chip-icon--${a.kind === "new_app" ? "primary" : "up"}`} aria-hidden="true">
              <Show when={a.kind === "new_app"} fallback={<UpIcon size={24} />}>
                <WarningIcon size={24} />
              </Show>
            </span>
            <div class="alert__text">
              <span>
                <span class="alert__title">{alertTitle(a)}</span>
                <span class="alert__when">{alertWhen(a.at)}</span>
              </span>
              <span class="alert__what" title={a.app}>{alertText(a)}</span>
            </div>
            <div class="alert__actions">
              <Show when={a.kind === "unusual_upload"}>
                <button type="button" class="text-btn" onClick={() => void muteApp(a.app)}>
                  Don't warn about this app
                </button>
              </Show>
              <Show when={limitable(a.app)}>
                <Show
                  when={limitOf(limits(), a.app)?.blocked}
                  fallback={
                    <button
                      type="button"
                      class="text-btn"
                      aria-label={`Block ${a.name}`}
                      disabled={limits() === null || pending() !== null}
                      onClick={() => void changeLimit({ kind: "block", app: a.app }, a.name)}
                    >
                      Block
                    </button>
                  }
                >
                  <span class="alert__done">Blocked</span>
                </Show>
              </Show>
              <button type="button" class="text-btn" onClick={() => void ignoreAlert(a.id)}>
                Ignore
              </button>
            </div>
          </li>
        )}
      </For>
    </ul>
  );
}
