// What needs attention whatever the screen: a newer version, or a service that is not there.
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { screen } from "./place";
import { act, serviceNote } from "./serviceStore";
import { elevatedAction } from "./settings";
import { autoCheck, checkOnOpen, openReleasePage, putOfferAway } from "./updateStore";

export default function Strip() {
  // A newer version found as Sluice opened, until "Not now".
  const [offer, setOffer] = createSignal<string | null>(null);
  let alive = true;
  onCleanup(() => (alive = false));
  onMount(() => {
    // Once per launch, and only if the user switched it on.
    if (autoCheck()) checkOnOpen().then((version) => alive && setOffer(version), () => {});
  });
  // The screens that show nothing without the service say it where the rest would be.
  const note = () => (screen() === "log" || screen() === "settings" ? serviceNote() : null);
  return (
    <div class="strips">
      <Show when={note()}>
        {(n) => (
          <div class="strip" role="status">
            <p>{n().text}</p>
            <Show when={n().action}>
              {(a) => (
                <button type="button" class="do do--main" disabled={a().busy} onClick={() => void act(elevatedAction(a().kind, false), a().kind)}>
                  {a().label}
                </button>
              )}
            </Show>
          </div>
        )}
      </Show>
      <Show when={offer()}>
        {(version) => (
          <div class="strip" role="status">
            <p>Sluice {version()} is available.</p>
            <button type="button" class="do do--main" onClick={() => openReleasePage(version())}>
              Download
            </button>
            <button
              type="button"
              class="do"
              onClick={() => {
                setOffer(null);
                putOfferAway();
              }}
            >
              Not now
            </button>
          </div>
        )}
      </Show>
    </div>
  );
}
