// Saved sets of limits, on the Settings screen.
import { createSignal, Index, Show } from "solid-js";
import { ProfileIcon } from "../icons";
import { MAX_PROFILES, profileHelper, profileNameRefusal } from "../limits";
import { changeLimit, limits, pending } from "../limitsStore";
import { SettingRow, SettingsCard } from "../SettingsParts";

export default function ProfilesCard(props: { inTauri: boolean }) {
  const [name, setName] = createSignal("");
  const profiles = () => limits()?.profiles ?? [];
  const idle = () => props.inTauri && limits() !== null && pending() === null;
  // Saving under a name in use replaces that profile. The service folds only A to Z.
  const fold = (s: string) => s.replace(/[A-Z]/g, (c) => c.toLowerCase());
  const known = () => profiles().some((p) => fold(p.name) === fold(name().trim()));
  const refusal = () => {
    if (name() === "") return null;
    const why = profileNameRefusal(name().trim());
    if (why) return why;
    return !known() && profiles().length >= MAX_PROFILES ? `There are already ${MAX_PROFILES} profiles.` : null;
  };

  const save = async (e: Event) => {
    e.preventDefault();
    const wanted = name().trim();
    if (!wanted || refusal() || !idle()) return;
    if (await changeLimit({ kind: "profile_save", name: wanted }, wanted)) setName("");
  };

  return (
    <SettingsCard
      id="settings-profiles"
      title="Limit profiles"
      icon={<ProfileIcon size={24} />}
      description="Keep your limits as a set, then switch by hand or when you join a network. Blocks made for new programs stay as they are."
    >
      <SettingRow
        label="Save the limits of now"
        labelFor="settings-profile-name"
        helper={known() ? "Replaces the profile of that name." : "As a profile, such as Home or Phone hotspot."}
        helperId="settings-profile-note"
        note={refusal()}
        noteTone="error"
      >
        <form class="profile-save" onSubmit={(e) => void save(e)}>
          <input
            id="settings-profile-name"
            class="settings-input profile-save__name"
            type="text"
            maxlength={40}
            autocomplete="off"
            value={name()}
            aria-invalid={refusal() !== null}
            aria-describedby="settings-profile-note"
            disabled={!props.inTauri || limits() === null}
            onInput={(e) => setName(e.currentTarget.value)}
          />
          <button type="submit" class="btn btn--tonal" disabled={!idle() || !name().trim() || refusal() !== null}>
            Save
          </button>
        </form>
      </SettingRow>
      {/* By position: each poll brings new objects, and rows rebuilt would drop the focus. */}
      <Index each={profiles()}>
        {(p) => (
          <SettingRow label={p().name} helper={profileHelper(p(), limits()?.network)}>
            <button
              type="button"
              class="btn btn--tonal"
              aria-label={`Switch to ${p().name}`}
              disabled={!idle()}
              onClick={() => void changeLimit({ kind: "profile_apply", name: p().name }, p().name)}
            >
              Switch
            </button>
            <Show
              when={p().network !== null}
              fallback={
                <button
                  type="button"
                  class="btn btn--outlined"
                  aria-label={`Use ${p().name} on ${limits()?.network ?? "this network"}`}
                  disabled={!idle() || !limits()?.network}
                  onClick={() => void changeLimit({ kind: "profile_here", name: p().name }, p().name)}
                >
                  Use on {limits()?.network ?? "this network"}
                </button>
              }
            >
              <button
                type="button"
                class="btn btn--outlined"
                aria-label={`Stop switching to ${p().name} by network`}
                disabled={!idle()}
                onClick={() => void changeLimit({ kind: "profile_away", name: p().name }, p().name)}
              >
                Stop switching
              </button>
            </Show>
            <button
              type="button"
              class="text-btn"
              aria-label={`Delete ${p().name}`}
              disabled={!idle()}
              onClick={() => void changeLimit({ kind: "profile_delete", name: p().name }, p().name)}
            >
              Delete
            </button>
          </SettingRow>
        )}
      </Index>
    </SettingsCard>
  );
}
