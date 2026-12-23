// The fonts that are installed on this PC, for whoever misses theirs among the choices of Sluice.
import { invoke } from "@tauri-apps/api/core";
import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import { fontNames, pcFont, pcFontChoice } from "./look/look";
import { changeLook, look, shown } from "./look/lookStore";

export default function PcFont(props: { sample: string }) {
  const [installed, setInstalled] = createSignal<string[]>([]);
  onMount(() => void invoke<string[]>("fonts_list").then(setInstalled, () => {}));
  const names = createMemo(() => fontNames(installed(), look().font));
  const chosen = () => pcFont(look().font);
  const face = () => (chosen() === null ? undefined : { "font-family": shown().fonts.text });
  return (
    <Show when={names().length > 0}>
      <div class="fonts__pc" classList={{ "fonts__pc--chosen": chosen() !== null }} style={face()}>
        <select
          class="field__in"
          aria-label="A font on this PC"
          onChange={(e) => changeLook({ font: pcFontChoice(e.currentTarget.value) })}
        >
          <option value="" disabled hidden selected={chosen() === null}>
            Another font on this PC
          </option>
          <For each={names()}>
            {(name) => (
              <option value={name} selected={name === chosen()} style={{ "font-family": `"${name}"` }}>
                {name}
              </option>
            )}
          </For>
        </select>
        <Show when={chosen() !== null}>
          <span class="fonts__figures" aria-hidden="true">{props.sample}</span>
        </Show>
      </div>
    </Show>
  );
}
