import { test } from "node:test";
import assert from "node:assert/strict";
import { headline, hold, HOLD_MS, resting } from "./headline.ts";

const app = (name: string, bytes: number) => ({ app: `c:\\${name}.exe`, name, bytes });

test("one app with most of the traffic is named", () => {
  assert.equal(headline([app("Chrome", 800), app("Teams", 100), app("Spotify", 100)]), "Most of your traffic is Chrome");
});

test("two that make up most of it are named, the busier first", () => {
  assert.equal(
    headline([app("Teams", 300), app("Chrome", 400), app("Spotify", 200), app("Mail", 100)]),
    "Chrome and Teams make up most of your traffic",
  );
});

test("traffic spread over many apps says over how many", () => {
  assert.equal(headline("abcdefg".split("").map((n) => app(n, 100))), "Your traffic is spread over 7 apps");
});

test("a single app", () => {
  assert.equal(headline([app("Chrome", 100_000)]), "Only Chrome is using the network");
});

test("next to nothing is quiet, whoever it is", () => {
  assert.equal(headline([]), "The network is quiet");
  assert.equal(headline([app("Chrome", 900), app("Teams", 100)], 5000), "The network is quiet");
});

test("shared Windows services go by a name people know", () => {
  const svchost = { app: "c:\\windows\\system32\\svchost.exe", name: "Host Process for Windows Services", bytes: 9e6 };
  assert.equal(headline([svchost, app("Chrome", 1e5)]), "Most of your traffic is Windows services");
});

test("a sentence stays long enough to be read", () => {
  let shown = hold(null, "One", 0);
  shown = hold(shown, "Two", HOLD_MS - 1);
  assert.equal(shown.text, "One");
  shown = hold(shown, "Two", HOLD_MS);
  assert.equal(shown.text, "Two");
  shown = hold(shown, "Two", HOLD_MS + 5000);
  shown = hold(shown, "Three", HOLD_MS + 5001);
  assert.equal(shown.text, "Three", "counted from when it appeared, not from when it was last asked for");
});

test("without the service there is a sentence too", () => {
  assert.equal(resting("not_installed"), "Set up Sluice to see your traffic");
  assert.equal(resting("stopped"), "Sluice is stopped");
  assert.equal(resting("starting"), "Sluice is starting");
  for (const state of ["running", "stopping", "unknown", null] as const) assert.equal(resting(state), "No traffic to show");
});
