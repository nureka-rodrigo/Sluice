// Contract tests for the stylesheet: rules a reviewer would otherwise
// have to check by eye (WCAG contrast, M3 type tokens).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (name: string) => readFileSync(new URL(name, import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const styles = read("./styles.css");
const theme = read("./theme.css");

/** Declarations of every rule whose selector list contains `selector`. */
function decls(css: string, selector: string): Map<string, string>[] {
  const out: Map<string, string>[] = [];
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const selectors = m[1].split(",").map((s) => s.trim().replace(/\s+/g, " "));
    if (!selectors.includes(selector)) continue;
    const map = new Map<string, string>();
    for (const d of m[2].split(";")) {
      const i = d.indexOf(":");
      if (i > 0) map.set(d.slice(0, i).trim(), d.slice(i + 1).trim());
    }
    out.push(map);
  }
  return out;
}

/** The colour tokens of one scheme: dark sits on :root, light overrides it. */
function scheme(light: boolean): Map<string, string> {
  const tokens = new Map<string, string>();
  const blocks = light ? [decls(theme, ":root")[0], lightBlock()] : [decls(theme, ":root")[0]];
  for (const block of blocks) {
    for (const [name, value] of block) {
      if (/^#[0-9a-fA-F]{6}$/.test(value)) tokens.set(name, value);
    }
  }
  return tokens;
}

function lightBlock(): Map<string, string> {
  const rules = decls(theme, ':root[data-theme="light"]');
  assert.equal(rules.length, 1, 'theme.css has one :root[data-theme="light"] block');
  return rules[0];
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

/** `top` at `alpha` over `base`, as color-mix does for the hover layer. */
function mix(top: string, alpha: number, base: string): string {
  const ch = (h: string, i: number) => parseInt(h.slice(i, i + 2), 16);
  return (
    "#" +
    [1, 3, 5]
      .map((i) => Math.round(ch(top, i) * alpha + ch(base, i) * (1 - alpha)).toString(16).padStart(2, "0"))
      .join("")
  );
}

test("idle rows dim by colour, not opacity", () => {
  for (const rule of decls(styles, ".apps tr.idle")) {
    assert.ok(!rule.has("opacity"), "the whole idle row must not fade");
  }
  const cells = decls(styles, ".apps tr.idle td");
  assert.ok(
    cells.some((r) => r.get("color") === "var(--md-sys-color-on-surface-variant)"),
    "idle cells use on-surface-variant",
  );
  // Only the graphics may fade.
  for (const sel of [".apps tr.idle .app-icon", ".apps tr.idle .spark"]) {
    assert.ok(
      decls(styles, sel).some((r) => r.has("opacity")),
      `${sel} fades`,
    );
  }
  for (const m of styles.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (m[1].includes(".idle") && /opacity/.test(m[2])) {
      assert.match(m[1].trim(), /\.(app-icon|spark)\s*$/m, `only icons and sparklines fade: ${m[1].trim()}`);
    }
  }
});

test("idle text meets WCAG AA in both schemes, hovered or not", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const fg = t.get("--md-sys-color-on-surface-variant")!;
    const card = t.get("--md-sys-color-surface-container")!;
    const hovered = mix(t.get("--md-sys-color-on-surface")!, 0.08, card);
    for (const bg of [card, hovered]) {
      const ratio = contrast(fg, bg);
      assert.ok(ratio >= 4.5, `${light ? "light" : "dark"}: ${fg} on ${bg} is ${ratio.toFixed(2)}:1`);
    }
  }
});

test("chip uses the M3 label-large type tokens", () => {
  const want: Record<string, string> = {
    size: "14px",
    "line-height": "20px",
    weight: "500",
    tracking: "0.1px",
  };
  const root = decls(theme, ":root")[0];
  for (const [k, v] of Object.entries(want)) {
    assert.equal(root.get(`--md-sys-typescale-label-large-${k}`), v, `label-large-${k}`);
  }
  const chip = decls(styles, ".chip")[0];
  for (const [prop, token] of [
    ["font-family", "font"],
    ["font-size", "size"],
    ["line-height", "line-height"],
    ["font-weight", "weight"],
    ["letter-spacing", "tracking"],
  ]) {
    assert.equal(chip.get(prop), `var(--md-sys-typescale-label-large-${token})`, `.chip ${prop}`);
  }
});

test("rail_below_900px", () => {
  const m = styles.match(/@media \(max-width: 899px\)\s*\{([\s\S]*?\n\})/);
  assert.ok(m, "an @media (max-width: 899px) block exists");
  const inner = m[1];
  assert.ok(
    decls(inner, ".drawer").some((r) => r.get("width") === "80px"),
    "the drawer is an 80px rail",
  );
  assert.ok(
    decls(inner, ".drawer__label").some((r) => r.get("display") === "none"),
    "the nav labels are hidden",
  );
});

test("nav items show a focus ring", () => {
  const ring = decls(styles, ".nav-item:focus-visible");
  assert.ok(ring.some((r) => r.has("outline")), ".nav-item:focus-visible sets an outline");
});

test("theme_css_has_no_media_scheme", () => {
  assert.ok(!theme.includes("prefers-color-scheme"), "the theme is set by data-theme, not by a media query");
});

test("light_block_sets_color_scheme", () => {
  assert.equal(lightBlock().get("color-scheme"), "light");
  assert.equal(decls(theme, ":root")[0].get("color-scheme"), "dark");
});

test("chart_dialog_is_large", () => {
  const dialog = decls(styles, ".chart-dialog");
  assert.ok(dialog.some((r) => r.get("width") === "90vw"), ".chart-dialog is 90vw wide");
  assert.ok(dialog.some((r) => r.get("height") === "85vh"), ".chart-dialog is 85vh tall");
  assert.ok(
    decls(styles, ".chart-dialog::backdrop").some((r) => r.has("background")),
    ".chart-dialog::backdrop has a scrim background",
  );
});

test("drawer_collapsed_is_rail", () => {
  assert.ok(
    decls(styles, ".drawer--collapsed").some((r) => r.get("width") === "80px"),
    "a collapsed drawer is an 80px rail",
  );
  for (const sel of [".drawer--collapsed .drawer__label", ".drawer--collapsed .brand"]) {
    assert.ok(
      decls(styles, sel).some((r) => r.get("display") === "none"),
      `${sel} is hidden`,
    );
  }
});

test("no_trust_card", () => {
  const shell = readFileSync(new URL("./Shell.tsx", import.meta.url), "utf8");
  assert.ok(!/trust/i.test(styles), "styles.css has no trust card");
  assert.ok(!/trust/i.test(shell), "Shell.tsx has no trust card");
});

test("stats_grid_two_by_two", () => {
  assert.ok(
    decls(styles, ".content").some((r) => r.get("container-type") === "inline-size"),
    ".content is the container the stat grid answers to",
  );
  assert.ok(
    decls(styles, ".stats").some((r) => r.get("grid-template-columns") === "repeat(4, minmax(0, 1fr))"),
    ".stats is four columns by default",
  );
  const q = styles.match(/@container \(max-width: 1007px\)\s*\{([\s\S]*?\n\})/);
  assert.ok(q, "a container query narrows the grid at 1007px");
  assert.ok(
    decls(q[1], ".stats").some((r) => r.get("grid-template-columns") === "repeat(2, minmax(0, 1fr))"),
    "narrow content gets two columns, never three and one",
  );
});

test("drawer_width_animates_unless_motion_is_reduced", () => {
  assert.ok(
    decls(styles, ".drawer").some((r) => /width\s+var\(--md-sys-motion-duration-short4\)\s+var\(--md-sys-motion-easing-standard\)/.test(r.get("transition") ?? "")),
    ".drawer width transitions over 200ms with standard easing",
  );
});

test("chart_lines_are_solid", () => {
  const chart = read("./ActivityChart.tsx");
  assert.ok(!/dash\s*:/.test(chart), "no chart series is dashed");
  for (const sel of [".legend__down", ".legend__up"]) {
    const r = decls(styles, sel);
    assert.ok(r.length > 0, `${sel} exists`);
    assert.ok(r.every((d) => !/dashed/.test(d.get("border-top") ?? "")), `${sel} is a solid swatch`);
    assert.ok(r.some((d) => d.get("height") === "2px"), `${sel} is a 2px line swatch`);
  }
});

test("chart_lines_are_thin", () => {
  const chart = read("./ActivityChart.tsx");
  const width = Number(/const LINE_WIDTH = ([\d.]+);/.exec(chart)?.[1]);
  assert.ok(width > 0 && width <= 1.2, `the line width is at most 1.2px (is ${width})`);
  assert.equal((chart.match(/width: LINE_WIDTH/g) ?? []).length, 2, "both series use it");
  assert.ok(!/stroke: (down|up), width: \d/.test(chart), "no series sets its own width");
});

test("scrollbars_are_slim_and_themed", () => {
  const bar = decls(styles, "::-webkit-scrollbar")[0];
  assert.ok(bar, "the scrollbar is styled");
  for (const side of ["width", "height"]) {
    const px = Number(/^(\d+)px$/.exec(bar.get(side) ?? "")?.[1]);
    assert.ok(px > 0 && px <= 10, `the ${side} is at most 10px (the Windows default is 17px)`);
  }
  const thumb = decls(styles, "::-webkit-scrollbar-thumb")[0];
  assert.ok(thumb, "the thumb is styled");
  assert.ok(/var\(--md-sys-color-/.test(thumb.get("background-color") ?? ""), "the thumb takes its colour from a theme token");
  assert.ok(!/#[0-9a-f]{3,8}\b|rgba?\(/i.test(thumb.get("background-color") ?? ""), "no hard-coded colour");
  assert.ok(decls(styles, "::-webkit-scrollbar-track").some((r) => r.get("background") === "transparent"), "the track is clear");
});

test("top_apps_keeps_its_height", () => {
  const live = read("./views/Live.tsx");
  assert.ok(/top-apps__pad/.test(live), "Top apps pads to a fixed number of rows");
  assert.ok(
    decls(styles, ".top-apps__overlay").some((r) => r.get("position") === "absolute"),
    "the empty message overlays the padded rows",
  );
});

test("apps_and_connections_share_a_row_height", () => {
  assert.ok(
    decls(styles, ".apps, .conn").length === 0 && /\.apps, \.conn \{ --table-row-height: 56px; \}/.test(styles),
    "one variable sets the row height for both tables",
  );
  assert.ok(
    decls(styles, ".apps tbody tr:not(.empty) td").some((r) => r.get("height") === "var(--table-row-height)"),
    "Apps rows use the shared height",
  );
  assert.ok(
    decls(styles, ".conn td").some((r) => r.get("height") === "var(--table-row-height)"),
    "Connections rows use the shared height",
  );
});

test("connections_groups_fold", () => {
  const view = read("./views/Connections.tsx");
  assert.ok(/class="conn__group" onClick=/.test(view), "the group header row toggles on click");
  assert.ok(/class="conn__toggle"[\s\S]*?aria-expanded=/.test(view), "the keyboard handle reports expanded or not");
  assert.ok(/visibleRows\(g, collapsed\(\)\)/.test(view), "collapsed apps drop their rows from the table");
  assert.ok(/Expand all/.test(view) && /Collapse all/.test(view), "a control folds or opens every app");
  const end = view.slice(view.indexOf('class="conn-controls__end"'));
  assert.ok(
    end.indexOf("conn__all") > 0 && end.indexOf("conn__all") < end.indexOf('class="switch"'),
    "Collapse all sits before the switch, so the switch does not move when it appears",
  );
  assert.ok(!/<Show when=\{grouped\(\)\}>\s*<button[^>]*conn__all/.test(view), "the chip is not added or removed with grouping");
  assert.ok(
    decls(styles, ".conn__all--off").some((r) => r.get("visibility") === "hidden"),
    "off hides it but keeps its room",
  );
  assert.ok(decls(styles, ".conn-controls__end").some((r) => r.get("margin-left") === "auto"), "the pair hugs the right edge");
  assert.ok(/createSignal\(false\)/.test(view.slice(view.indexOf("grouped, setGrouped"))), "grouping stays off until the user turns it on");
  assert.ok(decls(styles, ".conn__group").some((r) => r.get("cursor") === "pointer"), "the header looks clickable");
  assert.ok(
    decls(styles, '.conn__toggle[aria-expanded="false"] .conn__chev').some((r) => /rotate/.test(r.get("transform") ?? "")),
    "the chevron turns when folded",
  );
  assert.ok(decls(styles, ".conn__toggle:focus-visible").length > 0, "the toggle shows a focus ring");
});

test("number_columns_have_fixed_widths", () => {
  for (const [table, view] of [[".top-apps", "./views/Live.tsx"], [".apps", "./views/Apps.tsx"]] as const) {
    assert.ok(
      decls(styles, table).some((r) => r.get("table-layout") === "fixed"),
      `${table} uses a fixed table layout`,
    );
    assert.ok(/<col class="col-num"/.test(read(view)), `${view} declares its number columns`);
  }
  const col = decls(styles, "col.col-num");
  assert.ok(col.some((r) => r.get("font-family") === "var(--md-ref-typeface-mono)"), "col-num measures in the mono font");
  assert.ok(col.some((r) => /9ch/.test(r.get("width") ?? "")), "col-num fits a 9-character rate such as 99.9 Mbps");
});

test("apps_numbers_align_right", () => {
  assert.ok(
    decls(styles, ".apps td.num").some((r) => r.get("text-align") === "right"),
    ".apps td.num beats `.apps td { text-align: left }`",
  );
});

test("connections_host_ellipsis", () => {
  for (const sel of [".conn__host", ".conn__ip"]) {
    const rules = decls(styles, sel);
    for (const [prop, want] of [["overflow", "hidden"], ["text-overflow", "ellipsis"], ["white-space", "nowrap"]]) {
      assert.ok(rules.some((r) => r.get(prop) === want), `${sel} sets ${prop}: ${want}`);
    }
  }
  assert.ok(
    decls(styles, ".conn__cell").some((r) => r.get("max-width") === "0" || r.get("min-width") === "0"),
    "the host cell may shrink below its text, so a long name cannot widen the table",
  );
  const view = read("./views/Connections.tsx");
  assert.ok(/<td class="conn__cell" title=\{hostTip\(\)\}>/.test(view), "the full host and IP are in the cell's title");
});

test("connections_closed_dim", () => {
  const dims = (r: Map<string, string>) =>
    r.has("opacity") || r.get("color") === "var(--md-sys-color-on-surface-variant)";
  assert.ok(
    [...decls(styles, ".conn--closed"), ...decls(styles, ".conn--closed td")].some(dims),
    ".conn--closed lowers emphasis",
  );
  // The text keeps AA contrast, so a whole closed row must not fade.
  for (const rule of decls(styles, ".conn--closed")) assert.ok(!rule.has("opacity"), "closed text does not fade");
});

test("connections_table_has_fixed_number_columns", () => {
  assert.ok(
    decls(styles, ".conn").some((r) => r.get("table-layout") === "fixed"),
    ".conn uses a fixed table layout",
  );
  const view = read("./views/Connections.tsx");
  const cols = view.match(/<colgroup>[\s\S]*?<\/colgroup>/)?.[0] ?? "";
  assert.equal((cols.match(/<col class="col-num"/g) ?? []).length, 3, "Down, Up and Open are col.col-num");
  assert.ok(
    decls(styles, ".conn col.col-num").some((r) => /9ch/.test(r.get("width") ?? "")),
    "the number columns fit a 9-character rate",
  );
  assert.ok(
    decls(styles, ".conn td.num").some((r) => r.get("text-align") === "right"),
    ".conn td.num beats `.conn td { text-align: left }`",
  );
});

test("connections_closed_text_meets_wcag_aa", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const fg = t.get("--md-sys-color-on-surface-variant")!;
    const row = t.get("--md-sys-color-surface-container")!;
    const hovered = mix(t.get("--md-sys-color-on-surface")!, 0.08, row);
    for (const bg of [row, hovered]) {
      assert.ok(contrast(fg, bg) >= 4.5, `${light ? "light" : "dark"}: closed text on ${bg}`);
    }
  }
});

test("connections_rows_are_keyed", () => {
  const view = read("./views/Connections.tsx");
  assert.ok(/<For each=\{[^}]*\}>/.test(view), "rows render through a keyed <For>");
  assert.ok(/keyConnections/.test(view), "rows are keyed by connection id");
});

/** The body of the first `@container (max-width: Npx)` block, braces balanced. */
function containerBlock(maxWidth: number): string {
  const start = styles.indexOf(`@container (max-width: ${maxWidth}px)`);
  assert.ok(start >= 0, `an @container (max-width: ${maxWidth}px) block exists`);
  let depth = 0;
  for (let i = styles.indexOf("{", start); i < styles.length; i++) {
    if (styles[i] === "{") depth++;
    if (styles[i] === "}" && --depth === 0) return styles.slice(styles.indexOf("{", start) + 1, i);
  }
  throw new Error("unbalanced @container block");
}

test("connections_table_fits_narrow_windows", () => {
  for (const rule of decls(styles, ".conn")) {
    assert.ok(!rule.has("min-width"), ".conn has no min-width: it fits its card instead of scrolling");
  }
  assert.ok(!/min-width:\s*960px/.test(styles), "no 960px minimum");
  assert.ok(
    decls(styles, ".conn-scroll").some((r) => r.get("container-type") === "inline-size"),
    "the card's scroller is the container the table answers to",
  );
  // 800px window: rail 80 + 2x16 padding leaves a 673px card, which must be in the narrow range.
  const narrow = containerBlock(919);
  for (const sel of [".conn col.conn-proto", ".conn col.conn-state", ".conn th.conn__proto", ".conn th.conn__state", ".conn td.conn__proto", ".conn td.conn__state"]) {
    assert.ok(decls(narrow, sel).some((r) => r.get("display") === "none"), `${sel} is hidden in the narrow block`);
  }
  assert.ok(/display:\s*none/.test(narrow), "the narrow block hides columns");
  assert.ok(/\.conn__proto-suffix\s*\{[^}]*display:\s*inline/.test(narrow), "the protocol shows beside the port when Proto is hidden");
  assert.ok(/\.conn__state-text\s*\{[^}]*clip-path/.test(narrow), "the state stays available to screen readers");
  // Wide layout: the suffix and state text stay out of sight.
  for (const sel of [".conn__proto-suffix", ".conn__state-text"]) {
    assert.ok(
      decls(styles, sel).some((r) => r.get("display") === "none"),
      `${sel} is hidden at full width`,
    );
  }
  assert.ok(/width:\s*96px/.test(containerBlock(639)), "the narrowest cards shrink the app column further");
});

test("connections_view_moves_proto_and_state_into_the_port_cell", () => {
  const view = read("./views/Connections.tsx");
  assert.ok(/class="conn__proto-suffix"/.test(view), "the port cell carries the protocol");
  assert.ok(/class="conn__state-text"/.test(view), "the port cell carries the state for screen readers");
  assert.ok(/<td class="conn__port" title=\{stateLabel/.test(view), "the port cell's title has the state");
  assert.ok(!/<td colSpan=\{4\}/.test(view), "group rows do not span into the hidden columns");
});

test("connections_empty_row_keeps_the_column_count", () => {
  const view = read("./views/Connections.tsx");
  const empty = view.match(/<tr class="empty">([\s\S]*?)<\/tr>/)?.[1] ?? "";
  assert.ok(empty !== "", "the empty-state row exists");
  assert.ok(!/colSpan=\{8\}/.test(view), "no row spans all eight columns: two are hidden when narrow and would become anonymous columns");
  assert.ok(/<td colSpan=\{6\}>\{emptyContent\(\)\}<\/td>/.test(empty), "the empty message spans the six columns that always show");
  assert.ok(/<td class="conn__proto" \/>/.test(empty) && /<td class="conn__state" \/>/.test(empty), "the two hideable columns get their own cells");
  // Every row type: spans plus cells equal the eight header columns (the hideable ones included).
  const header = (view.match(/\{ key: "\w+", label:/g) ?? []).length;
  assert.equal(header, 8, "eight header columns");
  const group = view.match(/<tr class="conn__group"[^>]*>([\s\S]*?)<\/tr>/)?.[1] ?? "";
  const width = (html: string) =>
    [...html.matchAll(/<td\b([^>]*)>/g)].reduce((n, m) => n + Number(/colSpan=\{(\d+)\}/.exec(m[1])?.[1] ?? 1), 0);
  assert.equal(width(empty), 8, "the empty row covers eight columns");
  assert.equal(width(group), 8, "a group row covers eight columns");
});

test("active_connections_card", () => {
  const live = read("./views/Live.tsx");
  assert.ok(!/Apps online/.test(live), "the Apps online card is gone");
  assert.ok(/Active connections/.test(live), "the dashboard has an Active connections card");
  assert.ok(/<button\b[^>]*class="stat card stat--action"/.test(live), "the card is a real button");
  assert.ok(/onClick=\{props\.onOpenConnections\}/.test(live), "activating the card opens Connections");
  assert.ok(/aria-label=/.test(live.slice(live.indexOf("stat--action"))), "the button has an accessible name explaining the count");
  const card = decls(styles, ".stat--action");
  assert.ok(card.length > 0, ".stat--action exists");
  assert.ok(card.some((r) => r.get("cursor") === "pointer"), "the card shows it is clickable");
  const ring = decls(styles, ".stat--action:focus-visible");
  assert.ok(ring.some((r) => r.has("outline")), "the card shows a focus ring");
  // .card clips its overflow, so an outset ring would be cut off.
  assert.ok(ring.some((r) => /^-/.test(r.get("outline-offset") ?? "")), "the focus ring sits inside the card");
  assert.ok(decls(styles, ".stat--action:hover").some((r) => r.has("background")), "the card has a hover layer");
});

test("one loading spinner is used wherever the app waits for data", () => {
  for (const file of ["./views/Live.tsx", "./views/Traffic.tsx", "./views/Connections.tsx"]) {
    const src = readFileSync(new URL(file, import.meta.url), "utf8");
    assert.ok(/import Loading from "\.\.\/Loading"/.test(src), `${file} uses the shared Loading component`);
    assert.ok(!/(Reading|Loading) (history|connections)…/.test(src), `${file} has no loading text`);
  }
  assert.ok(/@keyframes spinner-turn/.test(styles) && /@keyframes spinner-dash/.test(styles), "the spinner animates");
  assert.ok(
    decls(styles, ".spinner").some((r) => r.get("color") === "var(--md-sys-color-primary)"),
    "the spinner takes the primary colour from the theme",
  );
  assert.ok(/prefers-reduced-motion: reduce[\s\S]*animation: none !important/.test(styles), "reduced motion stops it");
});

test("quick answers show no spinner and no flicker", () => {
  assert.ok(
    decls(styles, ".loading").some((r) => /loading-in 120ms linear 200ms backwards/.test(r.get("animation") ?? "")),
    "the spinner stays hidden for the first 200 ms",
  );
  assert.ok(
    decls(styles, ".chart--stale").some((r) => r.get("transition-delay") === "200ms"),
    "a stale chart dims only after 200 ms",
  );
  const hook = readFileSync(new URL("./useHistory.ts", import.meta.url), "utf8");
  assert.ok(!/setEntry\(null\);\s*setFailed\(false\);\s*\}\s*if \(s\.key/.test(hook), "a new range keeps the old reply until the new one arrives");
});

test("the snackbar text and action meet WCAG AA on the inverse surface", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const surface = t.get("--md-sys-color-inverse-surface")!;
    for (const role of ["--md-sys-color-inverse-on-surface", "--md-sys-color-inverse-primary"]) {
      const ratio = contrast(t.get(role)!, surface);
      assert.ok(ratio >= 4.5, `${light ? "light" : "dark"}: ${role} on the inverse surface is ${ratio.toFixed(2)}:1`);
    }
  }
});

test("the snackbar announces itself and respects reduced motion", () => {
  const toast = readFileSync(new URL("./Toast.tsx", import.meta.url), "utf8");
  assert.ok(/role=\{t\.tone === "error" \? "alert" : "status"\}/.test(toast), "status for news, alert for failures");
  assert.ok(/prefers-reduced-motion: reduce[\s\S]*animation: none !important/.test(styles), "reduced motion stops the animation");
});

test("the usage lists show every row in a scrolling dialog, not on the page", () => {
  const list = readFileSync(new URL("./UsageList.tsx", import.meta.url), "utf8");
  assert.ok(list.includes("dialog.showModal()"), "Show all opens a modal dialog");
  assert.ok(!/setAll|Show fewer/.test(list), "the page list no longer expands in place");
  assert.ok(
    decls(styles, ".usage-dialog__scroll").some((r) => r.get("overflow-y") === "auto"),
    "the dialog scrolls its rows",
  );
  assert.ok(
    decls(styles, ".usage-dialog").some((r) => r.has("height")),
    "the dialog has a bounded height",
  );
  assert.ok(decls(styles, ".usage-dialog::backdrop").some((r) => r.has("background")), "scrim backdrop");
});

test("a picked row and an active chip keep AA contrast in both schemes", () => {
  for (const light of [false, true]) {
    const t = scheme(light);
    const bg = t.get("--md-sys-color-secondary-container")!;
    const ratio = contrast(t.get("--md-sys-color-on-secondary-container")!, bg);
    assert.ok(ratio >= 4.5, `${light ? "light" : "dark"}: on-secondary-container on secondary-container is ${ratio.toFixed(2)}:1`);
    // The bars inside a picked row are graphics: 3:1.
    for (const role of ["--sluice-down", "--sluice-up"]) {
      const g = contrast(t.get(role)!, bg);
      assert.ok(g >= 3, `${light ? "light" : "dark"}: ${role} on a picked row is ${g.toFixed(2)}:1`);
    }
  }
});

test("the scrubber handles are real sliders with a target of at least 24px", () => {
  const scrubber = readFileSync(new URL("./Scrubber.tsx", import.meta.url), "utf8");
  for (const attr of ['role="slider"', "aria-valuenow", "aria-valuetext", "onKeyDown", "setPointerCapture", "scrubber__grip"]) {
    assert.ok(scrubber.includes(attr), `Scrubber uses ${attr}`);
  }
  assert.ok(decls(styles, ".scrubber__handle").some((r) => r.get("width") === "24px"), "24px wide hit area");
  assert.ok(decls(styles, ".scrubber__track").some((r) => r.get("touch-action") === "none"), "a drag does not scroll the page");
});

test("rows, chips and scope bars are buttons that say whether they are on", () => {
  const list = readFileSync(new URL("./UsageList.tsx", import.meta.url), "utf8");
  const summary = readFileSync(new URL("./SummaryBar.tsx", import.meta.url), "utf8");
  const bar = readFileSync(new URL("./FilterBar.tsx", import.meta.url), "utf8");
  assert.ok(/<button[^>]*\n?[^>]*class="usage__row"/.test(list) && list.includes("aria-pressed"), "usage rows toggle");
  assert.ok(summary.includes("aria-pressed"), "scope bars toggle");
  assert.ok(bar.includes('aria-label={`Remove filter'), "chips say what they remove");
  assert.ok(bar.includes('aria-label="Active filters"'), "the chip bar is a named group");
});

test("the activity chart draws smooth curves, not straight segments", () => {
  const chart = readFileSync(new URL("./ActivityChart.tsx", import.meta.url), "utf8");
  assert.ok(chart.includes("uPlot.paths.spline"), "uses uPlot's monotone spline");
  assert.equal((chart.match(/paths: smooth/g) ?? []).length, 2, "both the download and the upload line");
});

test("the activity chart keeps its axis and its lines from jumping", () => {
  const chart = readFileSync(new URL("./ActivityChart.tsx", import.meta.url), "utf8");
  assert.equal((chart.match(/pxAlign: 0/g) ?? []).length, 2, "the lines are not snapped to whole pixels, so they scroll smoothly");
  assert.ok(chart.includes("holdScale") && chart.includes("easeTop"), "the y scale is held and eased");
  assert.ok(chart.includes("axisWidth = Math.max(axisWidth"), "the y axis only ever grows wider");
});
