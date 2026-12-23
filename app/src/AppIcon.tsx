import { Show } from "solid-js";
import { iconOf } from "./iconStore";
import { avatarLetter } from "./live";

/** A program's own icon, or the first letter of its name. Its name is always beside it. */
export default function AppIcon(props: { app: string; name: string }) {
  return (
    <span class="appicon" aria-hidden="true">
      <Show when={iconOf(props.app)} fallback={avatarLetter(props.name)}>
        {(url) => <img src={url()} alt="" />}
      </Show>
    </span>
  );
}
