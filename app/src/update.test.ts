import { test } from "node:test";
import assert from "node:assert/strict";
import {
  AUTO_CHECK_KEY,
  checkForUpdate,
  latestVersion,
  oneAtATime,
  readAutoCheck,
  RELEASES_URL,
  saveAutoCheck,
  updateText,
  type Fetch,
} from "./update.ts";

const release = (tag: string, more: object = {}) => ({ tag_name: tag, draft: false, prerelease: false, ...more });

const answering = (body: unknown, status = 200): Fetch =>
  () => Promise.resolve(new Response(JSON.stringify(body), { status }));

test("the newest release is picked by number, not by text or order", () => {
  assert.equal(latestVersion([release("v0.9.0"), release("v0.10.0"), release("v0.2.11")]), "0.10.0");
  assert.equal(latestVersion([release("v1.0.0"), release("v0.99.99")]), "1.0.0");
});

test("pre-releases count, drafts do not", () => {
  assert.equal(latestVersion([release("v0.1.2", { prerelease: true }), release("v0.2.0", { draft: true })]), "0.1.2");
});

test("tags that are not vX.Y.Z are skipped", () => {
  const odd = ["nightly", "v1.0", "v2.0.0-rc.1", "1.0.0/../..", "v01x.0.0"].map((t) => release(t));
  assert.equal(latestVersion([...odd, release("v0.1.0"), null, {}, { tag_name: 7 }]), "0.1.0");
  assert.equal(latestVersion(odd), null);
  assert.equal(latestVersion({ message: "Not Found" }), null);
});

test("a newer release is reported with its number", async () => {
  assert.deepEqual(await checkForUpdate("0.1.2", answering([release("v0.2.0")])), {
    state: "available",
    version: "0.2.0",
  });
});

test("the same or an older release means this is the latest", async () => {
  assert.deepEqual(await checkForUpdate("0.2.0", answering([release("v0.2.0")])), { state: "current" });
  assert.deepEqual(await checkForUpdate("0.3.0", answering([release("v0.2.0")])), { state: "current" });
});

test("every way of not getting an answer is a failed check", async () => {
  const failed = { state: "failed" };
  const offline: Fetch = () => Promise.reject(new TypeError("Failed to fetch"));
  const notJson: Fetch = () => Promise.resolve(new Response("<html>", { status: 200 }));
  assert.deepEqual(await checkForUpdate("0.1.2", offline), failed);
  assert.deepEqual(await checkForUpdate("0.1.2", answering([release("v9.0.0")], 403)), failed);
  assert.deepEqual(await checkForUpdate("0.1.2", notJson), failed);
  assert.deepEqual(await checkForUpdate("0.1.2", answering([])), failed);
  assert.deepEqual(await checkForUpdate("", answering([release("v9.0.0")])), failed);
});

test("a request that never answers is given up on", async () => {
  const silent: Fetch = (_url, init) =>
    new Promise((_resolve, reject) => init.signal?.addEventListener("abort", () => reject(new Error("aborted"))));
  assert.deepEqual(await checkForUpdate("0.1.2", silent, 10), { state: "failed" });
});

test("the request goes to the release list and carries no cookies or referrer", async () => {
  let seen: { url: string; init: RequestInit } | undefined;
  await checkForUpdate("0.1.2", (url, init) => {
    seen = { url, init };
    return answering([])(url, init);
  });
  assert.equal(seen?.url, RELEASES_URL);
  assert.ok(RELEASES_URL.startsWith("https://api.github.com/repos/nureka-rodrigo/Sluice/releases"));
  assert.equal(seen?.init.credentials, "omit");
  assert.equal(seen?.init.referrerPolicy, "no-referrer");
});

test("checking when Sluice opens is off unless it was switched on", () => {
  const saved = new Map<string, string>();
  const storage = {
    getItem: (k: string) => saved.get(k) ?? null,
    setItem: (k: string, v: string) => void saved.set(k, v),
  };
  assert.equal(readAutoCheck(storage), false);
  saveAutoCheck(storage, true);
  assert.equal(readAutoCheck(storage), true);
  saveAutoCheck(storage, false);
  assert.equal(readAutoCheck(storage), false);
  saved.set(AUTO_CHECK_KEY, "yes please");
  assert.equal(readAutoCheck(storage), false);
});

test("blocked storage means off, and saving does not throw", () => {
  const blocked = {
    getItem: (): string | null => {
      throw new Error("blocked");
    },
    setItem: () => {
      throw new Error("blocked");
    },
  };
  assert.equal(readAutoCheck(blocked), false);
  assert.equal(readAutoCheck(undefined), false);
  assert.doesNotThrow(() => saveAutoCheck(blocked, true));
});

test("a second call while one runs joins it, a later call runs again", async () => {
  let runs = 0;
  let finish = () => {};
  const once = oneAtATime(() => {
    runs += 1;
    return new Promise<void>((resolve) => (finish = resolve));
  });
  const first = once();
  assert.equal(once(), first);
  assert.equal(runs, 1);
  finish();
  await first;
  void once();
  assert.equal(runs, 2);
});

test("each state of a check has its line, with no semicolons", () => {
  assert.equal(updateText(null), "");
  assert.equal(updateText({ state: "checking" }), "Checking.");
  assert.equal(updateText({ state: "current" }), "You have the latest version.");
  assert.equal(updateText({ state: "available", version: "0.2.0" }), "Sluice 0.2.0 is available.");
  assert.equal(updateText({ state: "failed" }), "Could not check for updates.");
});
