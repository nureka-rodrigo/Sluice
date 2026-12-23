import { Show, type JSX } from "solid-js";
import { connected } from "./liveStore";
import { act, serviceNote } from "./serviceStore";
import { elevatedAction } from "./settings";

/** What lies over a river that is dry, and what would fill it again. */
export function BedNote(props: { text: string; children?: JSX.Element }) {
  return (
    <div class="bed" role="status">
      <p>{props.text}</p>
      {props.children}
    </div>
  );
}

/**
 * Says why there is no traffic to show, as long as nobody measures it. `also` is what still holds without the
 * service, and `promise` what to know before setting it up.
 */
export default function Bed(props: { also?: string; promise?: string }) {
  return (
    <Show when={!connected() && serviceNote()}>
      {(note) => (
        <BedNote text={note().text}>
          <Show when={props.also}>
            <p class="bed__also">{props.also}</p>
          </Show>
          <Show when={note().action}>
            {(a) => (
              <button type="button" class="do do--main" disabled={a().busy} onClick={() => void act(elevatedAction(a().kind, false), a().kind)}>
                {a().label}
              </button>
            )}
          </Show>
          <Show when={props.promise}>
            <p class="bed__promise">{props.promise}</p>
          </Show>
        </BedNote>
      )}
    </Show>
  );
}
