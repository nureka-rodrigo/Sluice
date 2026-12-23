// How Sluice looks. Lies over the bank, so that every change shows on the user's own traffic at once.
import { For, onCleanup, onMount, Show, type JSX } from "solid-js";
import Choice from "./Choice";
import type { RateUnit } from "./format";
import { CloseIcon } from "./icons";
import { DEFAULT_LOOK, FONTS, PICTURES, SIZE, type Look, type ModeChoice, type MotionChoice, type Spacing } from "./look/look";
import { changeLook, look, shown } from "./look/lookStore";
import { ownPalette } from "./look/own";
import { THEMES, type Palette } from "./look/themes";
import { setLookOpen } from "./place";
import { chooseRateUnit, rateUnit } from "./rateUnitStore";

const MODES: { value: ModeChoice; label: string }[] = [
  { value: "windows", label: "Match Windows" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];
const PICTURE_NAMES: { value: Look["picture"]; label: string }[] = PICTURES.map((value) => ({
  value,
  label: value[0].toUpperCase() + value.slice(1),
}));
const SPACINGS: { value: Spacing; label: string }[] = [
  { value: "roomy", label: "Roomy" },
  { value: "compact", label: "Compact" },
];
const MOTIONS: { value: MotionChoice; label: string }[] = [
  { value: "windows", label: "Match Windows" },
  { value: "full", label: "Full" },
  { value: "calm", label: "Calm" },
  { value: "still", label: "Still" },
];
const MOTION_NOTES: Record<MotionChoice, string> = {
  windows: "Full, or still when animations are off in Windows.",
  full: "The river flows.",
  calm: "The river flows without the lines on it.",
  still: "The picture changes once a second and nothing glides.",
};
const UNITS: { value: RateUnit; label: string }[] = [
  { value: "bits", label: "Bits per second" },
  { value: "bytes", label: "Bytes per second" },
];

export default function LookPanel() {
  let panel!: HTMLElement;
  const before = document.activeElement as HTMLElement | null;
  const close = () => setLookOpen(false);
  onMount(() => {
    panel.focus();
    // The rest of the page stays in use, so Esc counts wherever the focus is.
    const escape = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", escape);
    onCleanup(() => {
      window.removeEventListener("keydown", escape);
      before?.focus();
    });
  });
  const own = () => look().theme === "own";
  return (
    <aside class="look onland" ref={panel} role="dialog" aria-label="Look" tabindex={-1}>
      <div class="look__head">
        <h2 class="look__title">Look</h2>
        <button type="button" class="plain" aria-label="Close" onClick={close}>
          <CloseIcon size={20} />
        </button>
      </div>
      <div class="look__body">
        <Part title="Theme">
          <div class="themes" role="radiogroup" aria-label="Theme">
            <For each={THEMES}>{(t) => <Theme key={t.key} name={t.name} palette={t[shown().mode]} />}</For>
            <Theme key="own" name="Your own" palette={ownPalette(look().own.water, look().own.land, shown().mode)} />
          </div>
          <Show when={own()}>
            <div class="own">
              <Colour label="Water" value={look().own.water} onPick={(water) => changeLook({ own: { ...look().own, water } })} />
              <Colour label="Land" value={look().own.land} onPick={(land) => changeLook({ own: { ...look().own, land } })} />
              <p class="look__note">Sluice picks the other colours to go with these two, and keeps the text easy to read.</p>
            </div>
          </Show>
          <Choice name="look-mode" label="Light or dark" options={MODES} value={look().mode} onPick={(mode) => changeLook({ mode })} />
        </Part>
        <Part title="Picture">
          <Choice name="look-picture" label="Picture" options={PICTURE_NAMES} value={look().picture} onPick={(picture) => changeLook({ picture })} />
        </Part>
        <Part title="Font">
          <div class="fonts" role="radiogroup" aria-label="Font">
            <For each={Object.entries(FONTS)}>
              {([key, font]) => (
                <label class="fonts__one">
                  <input type="radio" class="unseen" name="look-font" checked={look().font === key} onChange={() => changeLook({ font: key })} />
                  <span class="fonts__face" style={{ "font-family": font.text }}>
                    {font.name}
                    <span class="fonts__figures" style={{ "font-family": font.display, "font-size": `${1.3 * font.displayScale}rem` }}>
                      24.8 Mbps
                    </span>
                  </span>
                </label>
              )}
            </For>
          </div>
          <label class="slider">
            <span class="slider__what">Text size</span>
            <input
              type="range"
              min={SIZE.least}
              max={SIZE.most}
              step={SIZE.step}
              value={look().size}
              aria-valuetext={`${look().size}%`}
              // While it is dragged the page must not grow under the pointer, so only the end counts.
              onChange={(e) => changeLook({ size: Number(e.currentTarget.value) })}
            />
            <output class="flow">{look().size}%</output>
          </label>
        </Part>
        <Part title="Spacing">
          <Choice name="look-spacing" label="Spacing" options={SPACINGS} value={look().spacing} onPick={(spacing) => changeLook({ spacing })} />
        </Part>
        <Part title="Motion">
          <Choice name="look-motion" label="Motion" options={MOTIONS} value={look().motion} onPick={(motion) => changeLook({ motion })} />
          <p class="look__note">{MOTION_NOTES[look().motion]}</p>
        </Part>
        <Part title="Speeds">
          <Choice name="look-unit" label="Speeds" options={UNITS} value={rateUnit()} onPick={chooseRateUnit} />
        </Part>
        <button type="button" class="link" onClick={() => changeLook(DEFAULT_LOOK)}>
          Reset to the original look
        </button>
      </div>
    </aside>
  );
}

function Part(props: { title: string; children: JSX.Element }) {
  return (
    <section class="look__part">
      <h3 class="look__what">{props.title}</h3>
      {props.children}
    </section>
  );
}

function Colour(props: { label: string; value: string; onPick: (hex: string) => void }) {
  return (
    <label class="own__one">
      <input type="color" value={props.value} onInput={(e) => props.onPick(e.currentTarget.value.toUpperCase())} />
      {props.label}
    </label>
  );
}

/** A theme as a small river with its wall, bank and a gate that holds something back. */
function Theme(props: { key: string; name: string; palette: Palette }) {
  const p = () => props.palette;
  return (
    <label class="themes__one">
      <input type="radio" class="unseen" name="look-theme" checked={look().theme === props.key} onChange={() => changeLook({ theme: props.key })} />
      <span class="themes__picture">
        <svg viewBox="0 0 96 60" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
          <rect width="66" height="60" fill={p().water} />
          <rect x="66" width="30" height="60" fill={p().land} />
          <path d="M0 14C18 10 30 20 44 17S60 11 66 11V21C58 21 52 31 40 32S16 27 0 31Z" fill={p().down} />
          <path d="M0 35C16 31 30 37 42 36S60 38 66 38V41C58 41 50 40 40 40S14 36 0 39Z" fill={p().up} />
          <path d="M0 42C14 39 28 43 42 43S60 45 66 45V48C58 48 52 49 40 49S14 45 0 49Z" fill={p().down} />
          <path d="M66 0H68V9H66ZM66 23H68V36H66ZM66 50H68V60H66Z" fill={p().ink} />
          <rect x="63.500" y="4" width="7" height="5" rx="1" fill={p().ink} />
          <rect x="63.500" y="31" width="7" height="8" rx="1" fill={p().gate} />
          <path d="M75 15H89M75 43H86" stroke={p().ink} stroke-width="2.500" stroke-linecap="round" />
        </svg>
      </span>
      <span class="themes__name">{props.name}</span>
    </label>
  );
}
