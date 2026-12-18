import { test } from "node:test";
import assert from "node:assert/strict";
import { connectionStream, type StreamIo } from "./connectionsStream.ts";
import type { ConnectionsFrame } from "./types.ts";

const frame = (unix_ms: number): ConnectionsFrame => ({ unix_ms, rows: [], omitted: 0, untracked: 0 });
const tick = () => new Promise((r) => setImmediate(r));

/** A fake bridge that records calls and lets the test deliver events and resolve `listen`. */
function fake(opts: { manualListen?: boolean } = {}) {
  const calls: string[] = [];
  const handlers: ((f: ConnectionsFrame) => void)[] = [];
  const resolvers: (() => void)[] = [];
  let hidden = false;
  const io: StreamIo = {
    listen: (cb) => {
      calls.push("listen");
      handlers.push(cb);
      const un = () => calls.push("unlisten");
      if (!opts.manualListen) return Promise.resolve(un);
      return new Promise((res) => resolvers.push(() => res(un)));
    },
    start: () => (calls.push("start"), Promise.resolve()),
    stop: () => (calls.push("stop"), Promise.resolve()),
    hidden: () => hidden,
  };
  return {
    io,
    calls,
    emit: (f: ConnectionsFrame, which = handlers.length - 1) => handlers[which](f),
    resolveListen: () => resolvers.shift()!(),
    setHidden: (h: boolean) => (hidden = h),
  };
}

test("connections_listen_before_start_and_clean_up", async () => {
  const b = fake();
  const got: number[] = [];
  const s = connectionStream(b.io, (f) => got.push(f.unix_ms));
  s.mount();
  await tick();
  assert.deepEqual(b.calls, ["listen", "start"], "listens first, then subscribes");
  b.emit(frame(1));
  assert.deepEqual(got, [1]);
  s.unmount();
  assert.deepEqual(b.calls, ["listen", "start", "unlisten", "stop"], "unmount unlistens and stops");
  b.emit(frame(2));
  assert.deepEqual(got, [1], "a late frame after cleanup is ignored");
});

test("connections_unmount_before_listen_resolves_never_starts", async () => {
  const b = fake({ manualListen: true });
  const s = connectionStream(b.io, () => assert.fail("no frame expected"));
  s.mount();
  s.unmount();
  b.resolveListen();
  await tick();
  assert.deepEqual(b.calls, ["listen", "stop", "unlisten"], "the late listener is dropped and start is never sent");
});

test("connections_hidden_window_stops_and_shown_window_restarts", async () => {
  const b = fake();
  const got: number[] = [];
  const s = connectionStream(b.io, (f) => got.push(f.unix_ms));
  s.mount();
  await tick();
  b.setHidden(true);
  s.visibilityChanged();
  assert.deepEqual(b.calls.slice(2), ["unlisten", "stop"]);
  b.emit(frame(1));
  assert.deepEqual(got, [], "no frames while hidden");
  s.visibilityChanged();
  await tick();
  assert.deepEqual(b.calls.slice(2), ["unlisten", "stop"], "still hidden: nothing restarts");
  b.setHidden(false);
  s.visibilityChanged();
  await tick();
  assert.deepEqual(b.calls.slice(4), ["listen", "start"]);
  b.emit(frame(3));
  assert.deepEqual(got, [3], "the old listener stays dead, the new one delivers");
  b.emit(frame(4), 0);
  assert.deepEqual(got, [3]);
});

test("connections_shown_after_unmount_does_not_restart", async () => {
  const b = fake();
  const s = connectionStream(b.io, () => {});
  s.mount();
  await tick();
  s.unmount();
  b.setHidden(false);
  s.visibilityChanged();
  await tick();
  assert.deepEqual(b.calls, ["listen", "start", "unlisten", "stop"]);
});

test("connections_mount_while_hidden_waits_for_the_window", async () => {
  const b = fake();
  b.setHidden(true);
  const s = connectionStream(b.io, () => {});
  s.mount();
  await tick();
  assert.deepEqual(b.calls, []);
  b.setHidden(false);
  s.visibilityChanged();
  await tick();
  assert.deepEqual(b.calls, ["listen", "start"]);
});

test("connections_stop_is_idempotent", async () => {
  const b = fake();
  const s = connectionStream(b.io, () => {});
  s.mount();
  await tick();
  s.unmount();
  s.unmount();
  assert.equal(b.calls.filter((c) => c === "stop").length, 1);
});
