// Limits kept as sets, to switch between by hand or by the network this PC joins.
import { createSignal, createUniqueId, Index, Show } from "solid-js";
import { SetsIcon } from "./icons";
import { MAX_PROFILES, profileHelper, profileNameRefusal, type ProfileChange } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import Menu from "./Menu";
import Question from "./Question";
import { Pane, Sign } from "./Split";

// The service takes names for the same that differ only in these letters.
const fold = (s: string) => s.replace(/[A-Z]/g, (c) => c.toLowerCase());

export default function Profiles() {
  const field = createUniqueId();
  const note = createUniqueId();
  const [name, setName] = createSignal("");
  // The question closes before it is answered, so the name outlives it.
  const [doomed, setDoomed] = createSignal({ name: "", ask: false });
  const profiles = () => limits()?.profiles ?? [];
  const idle = () => limits() !== null && pending() === null;
  const network = () => limits()?.network ?? null;
  const known = () => profiles().some((p) => fold(p.name) === fold(name().trim()));
  const refusal = () => {
    if (name() === "") return null;
    return profileNameRefusal(name().trim()) ?? (!known() && profiles().length >= MAX_PROFILES ? `There are already ${MAX_PROFILES} profiles.` : null);
  };
  const change = (kind: ProfileChange, of: string) => changeLimit({ kind, name: of }, of);
  const save = async (e: Event) => {
    e.preventDefault();
    const wanted = name().trim();
    if (!wanted || refusal() !== null || !idle()) return;
    if (await change("profile_save", wanted)) setName("");
  };
  const ways = (p: { name: string; network: string | null }) => [
    ...(p.network !== null ? [{ label: `Do not switch on ${p.network}`, onPick: () => void change("profile_away", p.name) }] : []),
    ...(network() !== null && p.network !== network()
      ? [{ label: `Switch to it on ${network()}`, onPick: () => void change("profile_here", p.name) }]
      : []),
    { label: "Delete", onPick: () => setDoomed({ name: p.name, ask: true }) },
  ];

  return (
    <Pane title="Profiles" setting="profiles">
      <Sign icon={SetsIcon} name="Profiles" says={profiles().length > 0 ? String(profiles().length) : null} />
      <p class="note">Keep your limits as a set, and switch by hand or when you join a network. Blocks made for new programs stay as they are.</p>
      <Show when={profiles().length > 0}>
        <ul class="profiles">
          {/* By position: each reading brings new objects, and rows made anew would drop the focus. */}
          <Index each={profiles()}>
            {(p) => (
              <li class="profiles__one">
                <span class="profiles__name">{p().name}</span>
                <span class="profiles__acts">
                  <button type="button" class="do" aria-label={`Switch to ${p().name}`} disabled={!idle()} onClick={() => void change("profile_apply", p().name)}>
                    Switch
                  </button>
                  <Menu label="More" name={`More for ${p().name}`} disabled={!idle()} items={ways(p())} />
                </span>
                <span class="profiles__note">{profileHelper(p(), network())}</span>
              </li>
            )}
          </Index>
        </ul>
      </Show>
      <form class="keep" onSubmit={(e) => void save(e)}>
        <label class="keep__label" for={field}>Save the limits of now as</label>
        <input
          id={field}
          class="field__in keep__name"
          type="text"
          maxlength={40}
          autocomplete="off"
          spellcheck={false}
          value={name()}
          aria-invalid={refusal() !== null}
          aria-describedby={note}
          disabled={limits() === null}
          onInput={(e) => setName(e.currentTarget.value)}
        />
        <button type="submit" class="do" disabled={!idle() || !name().trim() || refusal() !== null}>
          Save
        </button>
        <p class="note keep__note" classList={{ "keep__note--wrong": refusal() !== null }} id={note} aria-live="polite">
          {refusal() ?? (known() ? "Replaces the profile of that name." : "A name such as Home or Phone hotspot.")}
        </p>
      </form>
      <Question
        open={doomed().ask}
        title={`Delete ${doomed().name}?`}
        yes="Delete"
        onYes={() => void change("profile_delete", doomed().name)}
        onClose={() => setDoomed((was) => ({ ...was, ask: false }))}
      >
        <p>The set of limits is gone for good. The limits you have now stay as they are.</p>
      </Question>
    </Pane>
  );
}
