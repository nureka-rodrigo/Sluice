import { test } from "node:test";
import assert from "node:assert/strict";
import { CALL_KEEPS_MS, parseCall, writeCall } from "./call.ts";

test("a call from the popup names an app, and is read once it is there", () => {
  const written = writeCall({ app: "c:\\a.exe", name: "A" }, 5000);
  assert.deepEqual(parseCall(written, 5200), { app: "c:\\a.exe", name: "A" });
});

test("a call that nobody answered in time is not answered later", () => {
  const written = writeCall({ app: "c:\\a.exe", name: "A" }, 5000);
  assert.equal(parseCall(written, 5000 + CALL_KEEPS_MS + 1), null);
  assert.equal(parseCall(written, 4000), null, "the clock was set back");
});

test("nothing, and anything damaged, is no call", () => {
  for (const raw of [null, "", "{", "[]", '{"app":5,"name":"A","at":5000}', '{"app":"","name":"A","at":5000}', '{"app":"c:\\\\a.exe","at":5000}']) {
    assert.equal(parseCall(raw, 5000), null, String(raw));
  }
});
