// Rules for every text of the window, wherever it is written.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";

const here = new URL("./", import.meta.url);
/** The old look, which goes at the end of the redesign. */
const OLD = /(Alert(List|sCard|sDialog)|BlockSwitch|CapChip|CapDialog|DataPlanCard|ListsCard|Lockdown\w+|PingCard|ProfilesCard|QuotaFields|ScheduleFields|SettingsParts|Toast|WifiCard|views\/Apps)\.tsx$/;
const sources = readdirSync(here, { recursive: true, encoding: "utf8" })
  .map((f) => f.replaceAll("\\", "/"))
  .filter((f) => /\.tsx?$/.test(f) && !/\.test\.ts$|^demo\//.test(f) && !OLD.test(f));

/** What a file can show: its strings, and the text between its tags where it has any. */
function* texts(code: string, tags = true): Generator<string> {
  const plain = code.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|\s)\/\/.*$/gm, "$1");
  for (const m of plain.matchAll(/"((?:[^"\\\n]|\\.)*)"|`((?:[^`\\]|\\.)*)`/g)) yield (m[1] ?? m[2]).replace(/\$\{[^{}]*\}/g, "…");
  if (tags) for (const m of plain.matchAll(/>([^<>{}]*[A-Za-z][^<>{}]*)</g)) yield m[1];
}

/** Two sentences run together. What follows is a word, as styles have a property and its colon there. */
const joined = (text: string) => /[\w.)”…%] ?; [A-Za-z]+[ ,.]/.test(text) || /[\w.)”…%] [—–] [A-Za-z]/.test(text);

test("the rule sees what it looks for", () => {
  const sample = 'const a = "Nothing is measured; start it."; // code; not text\nconst b = <p class="x">Stopped — start it</p>;\nconst c = `Blocked for ${n}; back later.`;';
  assert.deepEqual([...texts(sample)].filter(joined), ["Nothing is measured; start it.", "Blocked for …; back later.", "Stopped — start it"]);
  assert.ok(!joined("color: red; width: 4px"));
});

test("no text has a semicolon in it, or a dash between spaces", () => {
  assert.ok(sources.includes("ServicePane.tsx") && sources.includes("views/Settings.tsx") && sources.includes("settings.ts"));
  const found = sources.flatMap((file) => [...texts(readFileSync(new URL(file, here), "utf8"), file.endsWith("x"))].filter(joined).map((text) => `${file}: ${text.trim()}`));
  assert.deepEqual(found, []);
});

test("a question starts on its Cancel button", () => {
  const code = readFileSync(new URL("Question.tsx", here), "utf8");
  assert.match(code, /autofocus onClick=\{\(\) => props\.onClose\(\)\}>\s*Cancel/);
  assert.match(code, /showModal\(\)/, "as a dialog, which Escape closes and which keeps the keyboard");
});
