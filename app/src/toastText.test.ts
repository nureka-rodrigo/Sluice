import assert from "node:assert/strict";
import { test } from "node:test";
import { exportToast, toastDuration } from "./toastText.ts";

test("a saved export says where the file went", () => {
  assert.deepEqual(exportToast({ where: "C:\\Users\\me\\Downloads\\sluice-usage-1h.csv" }), {
    message: "Saved as C:\\Users\\me\\Downloads\\sluice-usage-1h.csv",
    tone: "info",
  });
});

test("a failed export says why, as an error", () => {
  assert.deepEqual(exportToast({ error: "access is denied" }), { message: "Could not save it: access is denied", tone: "error" });
  // Anything that is not a message is "unknown error", never "[object Object]".
  assert.equal(exportToast({ error: new Error("x") }).message, "Could not save it: unknown error");
  assert.equal(exportToast({ error: "" }).message, "Could not save it: unknown error");
});

test("errors stay up longer than confirmations", () => {
  assert.ok(toastDuration("error") > toastDuration("info"));
  assert.ok(toastDuration("info") >= 4_000);
});

test("a message with a button stays long enough to reach it", () => {
  assert.ok(toastDuration("info", true) > toastDuration("info"));
  assert.ok(toastDuration("error", true) >= toastDuration("error"));
});
