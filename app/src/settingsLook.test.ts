// Contract tests for the Settings screen's look: contrast of its colours in
// both schemes, and the rules that keep it accessible and easy to extend.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (name: string) => readFileSync(new URL(name, import.meta.url), "utf8");
const strip = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, "");
const theme = strip(read("./theme.css"));
const styles = strip(read("./styles.css"));
const view = read("./views/Settings.tsx");
const parts = read("./SettingsParts.tsx");

/** The hex colour tokens of one scheme: dark on :root, light overriding it. */
function scheme(light: boolean): Map<string, string> {
  const tokens = new Map<string, string>();
  const blocks = [...theme.matchAll(/(:root(?:\[data-theme="light"\])?)\s*\{([^{}]*)\}/g)];
  for (const [, sel, body] of blocks) {
    if (sel !== ":root" && !light) continue;
    for (const m of body.matchAll(/(--[\w-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)) tokens.set(m[1], m[2]);
  }
  return tokens;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** `top` at `alpha` over `base`, as color-mix does. */
function mix(top: string, alpha: number, base: string): string {
  const ch = (h: string, i: number) => parseInt(h.slice(i, i + 2), 16);
  return "#" + [1, 3, 5].map((i) => Math.round(ch(top, i) * alpha + ch(base, i) * (1 - alpha)).toString(16).padStart(2, "0")).join("");
}

test("status chip text meets 4.5:1 and its dot 3:1, in both schemes", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const name = light ? "light" : "dark";
    const chips: [string, string, string][] = [
      ["--sluice-on-positive-container", "--sluice-positive-container", "--sluice-positive"],
      ["--sluice-on-warning-container", "--sluice-warning-container", "--sluice-warning"],
      ["--md-sys-color-on-secondary-container", "--md-sys-color-secondary-container", "--md-sys-color-primary"],
      ["--md-sys-color-on-surface-variant", "--md-sys-color-surface-container-highest", "--md-sys-color-outline"],
    ];
    for (const [fg, bg, dot] of chips) {
      assert.ok(t.has(fg) && t.has(bg) && t.has(dot), `${name}: ${fg}, ${bg} and ${dot} are defined`);
      const text = contrast(t.get(fg)!, t.get(bg)!);
      assert.ok(text >= 4.5, `${name}: ${fg} on ${bg} is ${text.toFixed(2)}:1`);
      const mark = contrast(t.get(dot)!, t.get(bg)!);
      assert.ok(mark >= 3, `${name}: ${dot} on ${bg} is ${mark.toFixed(2)}:1`);
    }
  }
});

test("destructive buttons and the confirmation panel meet WCAG AA", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const name = light ? "light" : "dark";
    const card = t.get("--md-sys-color-surface-container")!;
    const error = t.get("--md-sys-color-error")!;
    assert.ok(contrast(error, card) >= 4.5, `${name}: Uninstall's text on the card`);
    assert.ok(contrast(t.get("--md-sys-color-on-error")!, error) >= 4.5, `${name}: Remove's text`);
    const panel = mix(error, 0.08, card);
    for (const role of ["--md-sys-color-on-surface", "--md-sys-color-on-surface-variant", "--md-sys-color-primary"]) {
      assert.ok(contrast(t.get(role)!, panel) >= 4.5, `${name}: ${role} on the confirmation panel`);
    }
    assert.ok(contrast(t.get("--md-sys-color-outline")!, card) >= 3, `${name}: the switch's off track on the card`);
  }
});

test("cards stack in one column, each the full width, with no position rules", () => {
  assert.match(styles, /\.settings \{[^}]*grid-template-columns: minmax\(0, 1fr\);/);
  for (const src of [styles, parts, view]) assert.ok(!/settings-card--wide|\bwide\b/.test(src.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "")), "no card opts into a width");
  assert.ok(!/\.settings > :first-child/.test(styles), "no card is placed by its position");
  assert.ok(!/\.settings[^{]*\{[^}]*max-width: 720px/.test(styles), "the screen is not capped narrow");
});

test("the Settings controls are native and named", () => {
  assert.match(parts, /type="checkbox"\s+role="switch"/, "the switch is a native checkbox with role switch");
  assert.match(parts, /role="radiogroup" aria-labelledby=/, "the theme choice is a named radio group");
  assert.match(parts, /type="radio"/, "segments are native radios");
  for (const sel of [".btn:focus-visible", ".switch-ctl__input:focus-visible + .switch-ctl__track"]) {
    assert.ok(styles.includes(`${sel} {`) && /outline: 2px solid/.test(styles.slice(styles.indexOf(`${sel} {`))), `${sel} shows a ring`);
  }
  assert.match(styles, /\.segmented__btn:has\(\.segmented__input:focus-visible\)/, "a focused segment shows a ring");
  assert.match(styles, /\.btn:disabled \{[^}]*cursor: not-allowed/, "disabled buttons say so");
  assert.match(styles, /\.switch-ctl__input:disabled \{ cursor: not-allowed; \}/, "a disabled switch says so");
});

test("the Uninstall confirmation is reachable and dismissable by keyboard", () => {
  assert.match(view, /aria-expanded=\{a === "uninstall" \? confirming\(\) : undefined\}/);
  assert.match(view, /aria-controls=\{a === "uninstall" \? "settings-uninstall-confirm" : undefined\}/);
  assert.match(view, /id="settings-uninstall-confirm"/);
  assert.match(view, /cancelBtn\?\.focus\(\)/, "opening moves focus to Cancel");
  assert.match(view, /e\.key === "Escape"/, "Escape closes it");
  assert.match(view, /tabindex="-1"/, "the state line can take focus after Remove");
  assert.match(view, /!card\(\)\.actions\.includes\("uninstall"\)/, "it closes when Uninstall is no longer offered");
});

test("no Settings screen text contains a semicolon", () => {
  // Visible strings: JSX text and string literals in the view and its parts.
  for (const src of [view, parts]) {
    const code = src.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
    for (const m of code.matchAll(/"([^"\n]*[A-Za-z][^"\n]*)"/g)) assert.ok(!m[1].includes(";"), m[1]);
    for (const m of code.matchAll(/>\s*([A-Z][^<>{}\n]*)\s*</g)) assert.ok(!m[1].includes(";"), m[1]);
  }
});

test("a card's width class is never set by a second, competing class binding", () => {
  // In Solid a reactive `class` rewrites the whole attribute, so any class that
  // `classList` added is lost when `class` changes. The Service card's busy
  // class once wiped another class off the card that way.
  const card = parts.slice(parts.indexOf("export function SettingsCard"), parts.indexOf("export function SettingRow"));
  const section = card.slice(card.indexOf("<section"), card.indexOf(">", card.indexOf("<section")));
  const hasClass = /\bclass=\{/.test(section);
  const hasClassList = /\bclassList=\{/.test(section);
  assert.equal(hasClass && hasClassList, false, "use one binding for every class on the card");
  assert.ok(section.includes("props.class"), "the card's own class is still applied");
});
