// How Sluice looks. Lies over the bank, so that every change shows on the user's own traffic at once.
import { For, onCleanup, onMount, Show, type JSX } from "solid-js";
import Choice from "./Choice";
import type { RateUnit } from "./format";
import { CloseIcon } from "./icons";
import { DEFAULT_LOOK, FONTS, PICTURES, SIZE, type Look, type ModeChoice, type MotionChoice, type Spacing } from "./look/look";
import { changeLook, look, shown } from "./look/lookStore";
import { ownPalette } from "./look/own";
import { THEMES, type Palette } from "./look/themes";
import PcFont from "./PcFont";
import { setLookOpen } from "./place";
import { chooseRateUnit, rateUnit } from "./rateUnitStore";
import type { SettingId } from "./settingList";
import ThemePicture from "./ThemePicture";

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
/** Shows the figures of a font. */
const SAMPLE = "24.8 Mbps";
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
    <aside class="look onland" ref={panel} role="dialog" aria-label="Look" tabindex={-1} data-setting="look">
      <div class="look__head">
        <h2 class="look__title">Look</h2>
        <button type="button" class="plain" aria-label="Close" onClick={close}>
          <CloseIcon size={20} />
        </button>
      </div>
      <div class="look__body">
        <Part title="Theme" setting="theme">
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
        <Part title="Picture" setting="picture">
          <Choice name="look-picture" label="Picture" options={PICTURE_NAMES} value={look().picture} onPick={(picture) => changeLook({ picture })} />
        </Part>
        <Part title="Font" setting="font">
          <div class="fonts">
            <div role="radiogroup" aria-label="Font">
              <For each={Object.entries(FONTS)}>
                {([key, font]) => (
                  <label class="fonts__one">
                    <input type="radio" class="unseen" name="look-font" checked={look().font === key} onChange={() => changeLook({ font: key })} />
                    <span class="fonts__face" style={{ "font-family": font.text }}>
                      {font.name}
                      <span class="fonts__figures" style={{ "font-family": font.display, "font-size": `${1.3 * font.displayScale}rem` }}>
                        {SAMPLE}
                      </span>
                    </span>
                  </label>
                )}
              </For>
            </div>
            <PcFont sample={SAMPLE} />
          </div>
          <label class="slider" data-setting="size">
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
        <Part title="Spacing" setting="spacing">
          <Choice name="look-spacing" label="Spacing" options={SPACINGS} value={look().spacing} onPick={(spacing) => changeLook({ spacing })} />
        </Part>
        <Part title="Motion" setting="motion">
          <Choice name="look-motion" label="Motion" options={MOTIONS} value={look().motion} onPick={(motion) => changeLook({ motion })} />
          <p class="look__note">{MOTION_NOTES[look().motion]}</p>
        </Part>
        <Part title="Speeds" setting="speeds">
          <Choice name="look-unit" label="Speeds" options={UNITS} value={rateUnit()} onPick={chooseRateUnit} />
        </Part>
        <button type="button" class="link" onClick={() => changeLook(DEFAULT_LOOK)}>
          Reset to the original look
        </button>
      </div>
    </aside>
  );
}

function Part(props: { title: string; setting: SettingId; children: JSX.Element }) {
  return (
    <section class="look__part" data-setting={props.setting}>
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

/** A theme, by what it looks like. */
function Theme(props: { key: string; name: string; palette: Palette }) {
  return (
    <label class="themes__one">
      <input type="radio" class="unseen" name="look-theme" checked={look().theme === props.key} onChange={() => changeLook({ theme: props.key })} />
      <span class="themes__picture">
        <ThemePicture palette={props.palette} />
      </span>
      <span class="themes__name">{props.name}</span>
    </label>
  );
}
