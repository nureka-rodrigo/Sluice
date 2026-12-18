import { For, Show } from "solid-js";
import { CloseIcon } from "./icons";
import { chipText, type Chip } from "./trafficData";

interface Props {
  chips: Chip[];
  onRemove: (chip: Chip) => void;
  onClear: () => void;
}

/** The filters in force, one chip each, with a way to take one out or all. Takes no room while there are none. */
export default function FilterBar(props: Props) {
  return (
    <Show when={props.chips.length > 0}>
      <div class="filter-bar" role="group" aria-label="Active filters">
        <For each={props.chips}>
          {(chip) => (
            <button
              type="button"
              class="active-chip"
              aria-label={`Remove filter ${chipText(chip)}`}
              title="Remove this filter"
              onClick={() => props.onRemove(chip)}
            >
              <span class="active-chip__text">{chipText(chip)}</span>
              <CloseIcon size={16} />
            </button>
          )}
        </For>
        <button type="button" class="text-btn" onClick={props.onClear}>
          Clear all
        </button>
      </div>
    </Show>
  );
}
