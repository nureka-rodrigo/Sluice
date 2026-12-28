// The lists that can be downloaded. Nothing is fetched until a button is pressed.
import { onMount, Show } from "solid-js";
import { blockList, countryList } from "./listsStore";
import Matter, { Item, One } from "./Matter";
import { SETTINGS } from "./settingList";

const day = (at: number) => new Date(at).toLocaleDateString("en-US", { month: "long", day: "numeric", year: "numeric" });

export default function ListSettings() {
  onMount(() => {
    void countryList.stamp();
    void blockList.stamp();
  });
  return (
    <Matter title="Lists">
      <p class="note">Sluice reads these on this PC. Nothing is downloaded until you ask for it.</p>
      <One setting="countries">
        <Row
          name={SETTINGS.countries.label}
          note="Shows the country of each address, and fills the map. About 11 MB from GitHub, from the public-domain IPtoASN data."
          list={countryList}
        />
      </One>
      <One setting="hosts">
        <Row
          name={SETTINGS.hosts.label}
          note="Marks traffic to names on Steven Black's list. It only marks them, and blocks nothing. About 1 MB from GitHub."
          list={blockList}
        />
      </One>
    </Matter>
  );
}

function Row(props: { name: string; note: string; list: typeof countryList | typeof blockList }) {
  const state = () => props.list.state();
  const here = () => state().at !== null;
  return (
    <Item name={props.name} note={`${props.note}${state().at ? ` Downloaded on ${day(state().at!)}.` : ""}`} trouble={state().error}>
      <Show when={here()}>
        <button type="button" class="do" aria-label={`Remove the list of ${props.name.toLowerCase()}`} disabled={state().busy} onClick={() => void props.list.remove()}>
          Remove
        </button>
      </Show>
      <button type="button" class="do" aria-label={`${here() ? "Update" : "Download"} the list of ${props.name.toLowerCase()}`} disabled={state().busy} onClick={() => void props.list.download()}>
        {state().busy ? "Downloading" : here() ? "Update" : "Download"}
      </button>
    </Item>
  );
}
