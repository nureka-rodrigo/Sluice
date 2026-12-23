// Find: narrows the screen while something is typed, and offers what it can lead to elsewhere.
import { createEffect, createMemo, createSignal, createUniqueId, Index, on, onCleanup, onMount, Show, type JSX } from "solid-js";
import AppIcon from "./AppIcon";
import { trafficQuery } from "./historyData";
import { list } from "./historyStore";
import { AppearanceIcon, CloseIcon, SCREEN_ICONS, SearchIcon } from "./icons";
import { jumps, type Jump } from "./jump";
import { limits } from "./limitsStore";
import { connected, snap } from "./liveStore";
import { plainName } from "./names";
import { finding, go, iconsOnly, listed, openApp, query, screen, setFinding, setQuery, showSetting, startFind, type Screen } from "./place";
import { SETTINGS, type SettingId } from "./settingList";
import { createTraffic } from "./useHistory";

/** What is narrowed on each screen. */
const LOOKS_FOR: Record<Exclude<Screen, "history">, string> = {
  now: "Find an app or a setting",
  connections: "Find an app, host or address",
  limits: "Find an app",
  log: "Find an alert",
  settings: "Find a setting",
};
const LOOKS_IN = { apps: "Find an app", hosts: "Find a host", types: "Find a type of traffic" };

const PAST_EVERY_MS = 60_000;
const nameOf = (j: Jump) => `${j.kind} ${j.key}`;

export default function Find() {
  let field: HTMLInputElement | undefined;
  let icon: HTMLButtonElement | undefined;
  const id = createUniqueId();
  const what = () => {
    const at = screen();
    return at === "history" ? LOOKS_IN[list()] : LOOKS_FOR[at];
  };
  onMount(() => {
    const key = (e: KeyboardEvent) => {
      if (!(e.ctrlKey && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k")) return;
      e.preventDefault();
      startFind();
    };
    window.addEventListener("keydown", key);
    onCleanup(() => window.removeEventListener("keydown", key));
  });
  // Over once something else is done than on the bank: a click there, when it has landed, as the bank
  // may fold and move what was clicked, or the keyboard going there.
  createEffect(() => {
    if (!finding()) return;
    const elsewhere = (e: Event) => {
      if (e.type === "focusin" && !(e.target as Element).matches(":focus-visible")) return;
      // The path, as the click that opened Find was on an icon that is gone by now.
      if (!e.composedPath().some((n) => n instanceof Element && n.matches(".onland, .lane, .limits"))) setFinding(false);
    };
    window.addEventListener("click", elsewhere);
    window.addEventListener("focusin", elsewhere);
    onCleanup(() => {
      window.removeEventListener("click", elsewhere);
      window.removeEventListener("focusin", elsewhere);
    });
  });

  // Every app of the last month can be gone to, not only those that are on the network now.
  const past = createTraffic(
    () => (finding() && connected() ? { key: "30d", build: (at) => trafficQuery("30d", at) } : null),
    () => PAST_EVERY_MS,
  );
  const [typing, setTyping] = createSignal(false);
  const found = createMemo<Jump[]>(() => {
    if (!typing() || query().trim() === "") return [];
    const apps = new Map<string, { app: string; name: string }>();
    for (const a of [...snap().apps, ...(limits()?.rules ?? []), ...(past.data()?.apps ?? [])]) {
      if (a.app !== "" && !apps.has(a.app)) apps.set(a.app, { app: a.app, name: plainName(a.app, a.name) });
    }
    return jumps(query(), [...apps.values()], screen());
  });
  /** Those that are not on the bank anyway, right under the field. */
  const offered = createMemo(() => found().filter((j) => !(j.kind === "app" && listed().has(j.key))));

  // What the arrow keys have gone to. Before that Enter takes the likeliest, even when it is one on the bank.
  const [picked, setPicked] = createSignal<string | null>(null);
  createEffect(on(query, () => setPicked(null), { defer: true }));
  const next = () => offered().find((j) => nameOf(j) === picked()) ?? found()[0];
  const isNext = (j: Jump) => next() !== undefined && nameOf(next()!) === nameOf(j);
  const at = () => offered().findIndex(isNext);
  const step = (by: number) => {
    const to = offered()[Math.min(offered().length - 1, at() + by)];
    setPicked(to ? nameOf(to) : null);
  };
  const open = (j: Jump) => {
    // The way back is not into Find.
    field?.blur();
    setFinding(false);
    setQuery("");
    if (j.kind === "app") openApp(j.key, j.label);
    else if (j.kind === "screen") go(j.key as Screen);
    else showSetting(j.key as SettingId);
  };

  return (
    <Show
      when={!iconsOnly()}
      fallback={
        <button ref={icon} type="button" class="plain" aria-label={what()} aria-keyshortcuts="Control+K" title={what()} onClick={startFind}>
          <SearchIcon size={20} />
        </button>
      }
    >
      <div class="finder">
        <label class="find" onPointerDown={() => setFinding(true)}>
          <SearchIcon size={18} />
          <input
            ref={field}
            type="text"
            role="combobox"
            autocomplete="off"
            spellcheck={false}
            placeholder={what()}
            aria-label={what()}
            aria-keyshortcuts="Control+K"
            aria-autocomplete="list"
            aria-expanded={offered().length > 0}
            aria-controls={offered().length > 0 ? id : undefined}
            aria-activedescendant={at() >= 0 ? `${id}-${at()}` : undefined}
            value={query()}
            onFocus={() => setTyping(true)}
            onBlur={() => setTyping(false)}
            onInput={(e) => {
              setFinding(true);
              setQuery(e.currentTarget.value);
            }}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                if (offered().length === 0) return;
                e.preventDefault();
                step(e.key === "ArrowDown" ? 1 : -1);
              }
              if (e.key === "Enter" && next()) {
                // Or the same key would press what the keyboard is given to.
                e.preventDefault();
                open(next()!);
              }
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
                startFind();
                setQuery("");
              }}
            >
              <CloseIcon size={16} />
            </button>
          </Show>
        </label>
        <Show when={offered().length > 0}>
          {/* The field keeps the keyboard while the pointer picks. */}
          <ul class="jumps" id={id} role="listbox" aria-label="Go to" onPointerDown={(e) => e.preventDefault()}>
            <Index each={offered()}>
              {(j, i) => (
                <li class="jumps__one" classList={{ "jumps__one--next": isNext(j()) }} id={`${id}-${i}`} role="option" aria-selected={isNext(j())} onClick={() => open(j())}>
                  <Sign jump={j()} />
                  <span class="jumps__name">{j().label}</span>
                  <span class="jumps__under">{j().under}</span>
                </li>
              )}
            </Index>
          </ul>
        </Show>
      </div>
    </Show>
  );
}

/** What it leads to, as a picture. */
function Sign(props: { jump: Jump }): JSX.Element {
  const place = () => (props.jump.kind === "setting" ? SETTINGS[props.jump.key as SettingId].where : (props.jump.key as Screen));
  const icon = () => {
    const Icon = place() === "look" ? AppearanceIcon : SCREEN_ICONS[place() as Screen];
    return <Icon size={19} />;
  };
  return (
    <Show when={props.jump.kind === "app"} fallback={<span class="jumps__sign">{icon()}</span>}>
      <AppIcon app={props.jump.key} name={props.jump.label} />
    </Show>
  );
}
