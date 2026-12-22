// The lists the user may download, in Settings. Nothing is fetched until a
// button is clicked.
import { For, onMount, Show } from "solid-js";
import { blockList, countryList } from "../listsStore";
import { GlobeIcon } from "../icons";
import { SettingRow, SettingsCard } from "../SettingsParts";

const day = (at: number) => new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });

export default function ListsCard(props: { inTauri: boolean }) {
  onMount(() => {
    if (!props.inTauri) return;
    void countryList.stamp();
    void blockList.stamp();
  });

  const rows = [
    {
      id: "settings-list-countries",
      label: "Countries",
      helper: "Shows the country of each address in Connections. About 11 MB from GitHub, public-domain IPtoASN data.",
      list: countryList,
    },
    {
      id: "settings-list-hosts",
      label: "Ad and malware hosts",
      helper: "Marks connections and traffic to names on Steven Black's list. It marks them only, nothing is blocked. About 1 MB from GitHub.",
      list: blockList,
    },
  ];

  return (
    <SettingsCard
      id="settings-lists"
      title="Lists"
      icon={<GlobeIcon size={24} />}
      description="Used on this PC only. Nothing is downloaded until you ask."
    >
      <For each={rows}>
        {(row) => (
        <SettingRow
          label={row.label}
          helper={
            row.list.state().at ? `${row.helper} Downloaded ${day(row.list.state().at!)}.` : row.helper
          }
          helperId={`${row.id}-note`}
          note={row.list.state().error}
          noteTone="error"
        >
          <div class="list-actions">
            <button
              type="button"
              class="btn btn--tonal"
              disabled={!props.inTauri || row.list.state().busy}
              aria-describedby={`${row.id}-note`}
              onClick={() => void row.list.download()}
            >
              {row.list.state().busy ? "Downloading…" : row.list.state().at !== null ? "Update" : "Download"}
            </button>
            <Show when={row.list.state().at !== null}>
              <button
                type="button"
                class="btn btn--outlined"
                disabled={row.list.state().busy}
                onClick={() => void row.list.remove()}
              >
                Remove
              </button>
            </Show>
          </div>
        </SettingRow>
        )}
      </For>
    </SettingsCard>
  );
}
