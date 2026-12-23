import { createEffect, onCleanup, onMount, Show } from "solid-js";
import { list } from "./historyStore";
import { CloseIcon, SearchIcon } from "./icons";
import { closeApp, finding, iconsOnly, query, screen, setFinding, setLookOpen, setQuery, type Screen } from "./place";

/** What Find looks through on each screen. The others have nothing to narrow. */
const LOOKS_FOR: Partial<Record<Screen, string>> = {
  now: "Find an app",
  connections: "Find an app, host or address",
  limits: "Find an app",
};
const LOOKS_IN = { apps: "Find an app", hosts: "Find a host", types: "Find a type of traffic" };

export default function Find() {
  let field: HTMLInputElement | undefined;
  let icon: HTMLButtonElement | undefined;
  onMount(() => {
    const key = (e: KeyboardEvent) => {
      if (!(e.ctrlKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k")) return;
      e.preventDefault();
      open();
    };
    window.addEventListener("keydown", key);
    onCleanup(() => window.removeEventListener("keydown", key));
  });
  const what = () => (screen() === "history" ? LOOKS_IN[list()] : LOOKS_FOR[screen()]);
  const open = () => {
    if (!what()) return;
    // The field is on the bank, under whatever lies there.
    setLookOpen(false);
    closeApp();
    // With only icons on the bank this is what brings the field.
    setFinding(true);
    field?.select();
  };
  // Over once something else is done than on the bank: a click there, when it has landed, as the bank
  // may fold and move what was clicked, or the keyboard going there.
  createEffect(() => {
    if (!finding()) return;
    const elsewhere = (e: Event) => {
      if (e.type === "focusin" && !(e.target as Element).matches(":focus-visible")) return;
      // The path, as the click that opened Find was on an icon that is gone by now.
      if (!e.composedPath().some((n) => n instanceof Element && n.matches(".onland, .lane"))) setFinding(false);
    };
    window.addEventListener("click", elsewhere);
    window.addEventListener("focusin", elsewhere);
    onCleanup(() => {
      window.removeEventListener("click", elsewhere);
      window.removeEventListener("focusin", elsewhere);
    });
  });
  return (
    <Show
      when={what() && !iconsOnly()}
      fallback={
        <Show when={what()}>
          <button ref={icon} type="button" class="plain" aria-label={what()} aria-keyshortcuts="Control+K" title={what()} onClick={open}>
            <SearchIcon size={20} />
          </button>
        </Show>
      }
    >
      <label class="find">
        <SearchIcon size={18} />
        <input
          ref={field}
          type="text"
          spellcheck={false}
          placeholder={what()}
          aria-label={what()}
          aria-keyshortcuts="Control+K"
          value={query()}
          onFocus={() => setFinding(true)}
          onInput={(e) => setQuery(e.currentTarget.value)}
          onKeyDown={(e) => {
            if (e.key !== "Escape") return;
            if (query() === "") {
              field?.blur();
              setFinding(false);
              icon?.focus();
            }
            setQuery("");
          }}
        />
        <Show when={query() !== ""}>
          <button
            type="button"
            class="find__clear"
            aria-label="Clear"
            onClick={() => {
              open();
              setQuery("");
            }}
          >
            <CloseIcon size={16} />
          </button>
        </Show>
      </label>
    </Show>
  );
}
