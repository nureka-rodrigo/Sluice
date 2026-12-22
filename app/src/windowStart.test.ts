import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const conf = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
const main = conf.app.windows.find((w: { label: string }) => w.label === "main");

test("the main window starts hidden and maximised, so no empty frame is seen", () => {
  assert.equal(main.maximized, true);
  assert.equal(main.visible, false);
  // Built by the Rust side, which leaves it out at sign-in and builds it again after a close.
  assert.equal(main.create, false);
});

test("the page shows the window once it has painted", () => {
  const entry = readFileSync(new URL("./index.tsx", import.meta.url), "utf8");
  assert.ok(entry.includes('invoke("show_main_window")'));
  const read = (file: string) => readFileSync(new URL(`../src-tauri/src/${file}`, import.meta.url), "utf8");
  assert.ok(/generate_handler!\[\s*window::show_main_window/.test(read("main.rs")), "the command is registered");
  assert.ok(read("window.rs").includes("SHOW_FALLBACK"), "a timer shows the window if the page never does");
});
