import assert from "node:assert/strict";
import { test } from "node:test";
import { LINUX, platformOf, WINDOWS, type Platform } from "./platform.ts";

const texts = (p: Platform) =>
  Object.values(p).flatMap((v: unknown) => (typeof v === "string" ? [v] : typeof v === "function" ? [String(v("start"))] : []));

test("the web view says which system it is on", () => {
  const webView2 = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";
  const webKitGtk = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";
  assert.equal(platformOf(webView2), WINDOWS);
  assert.equal(platformOf(webKitGtk), LINUX);
  assert.equal(platformOf(""), WINDOWS);
});

test("Linux texts do not speak of Windows", () => {
  for (const text of texts(LINUX)) assert.doesNotMatch(text, /Windows|\.exe|administrator terminal|ProgramData/);
});

test("no text has a semicolon", () => {
  for (const text of [...texts(WINDOWS), ...texts(LINUX)]) assert.doesNotMatch(text, /;/);
});
