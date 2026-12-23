import assert from "node:assert/strict";
import { mock, test } from "node:test";
import { createCountdown } from "./countdown.ts";

function start(ms: number) {
  mock.timers.enable({ apis: ["setTimeout", "Date"] });
  let ended = 0;
  const count = createCountdown(() => ended++, 2000);
  count.start(ms);
  return { ...count, ended: () => ended, after: (t: number) => mock.timers.tick(t) };
}

test("it ends once its time is over", (t) => {
  t.after(() => mock.timers.reset());
  const c = start(5000);
  c.after(4999);
  assert.equal(c.ended(), 0);
  c.after(1);
  assert.equal(c.ended(), 1);
});

test("while it is held no time passes", (t) => {
  t.after(() => mock.timers.reset());
  const c = start(5000);
  c.after(1000);
  c.hold();
  c.after(60_000);
  assert.equal(c.ended(), 0);
  c.release();
  c.after(3999);
  assert.equal(c.ended(), 0);
  c.after(1);
  assert.equal(c.ended(), 1);
});

test("let go at the last moment it stays long enough to be seen", (t) => {
  t.after(() => mock.timers.reset());
  const c = start(5000);
  c.after(4900);
  c.hold();
  c.release();
  c.after(1999);
  assert.equal(c.ended(), 0);
  c.after(1);
  assert.equal(c.ended(), 1);
});

test("held twice and let go once it is still held", (t) => {
  t.after(() => mock.timers.reset());
  const c = start(5000);
  c.hold();
  c.hold();
  c.release();
  c.after(60_000);
  assert.equal(c.ended(), 0);
  c.release();
  c.after(5000);
  assert.equal(c.ended(), 1);
});

test("stopped or started again it ends once at most", (t) => {
  t.after(() => mock.timers.reset());
  const c = start(5000);
  c.after(3000);
  c.start(5000);
  c.after(4999);
  assert.equal(c.ended(), 0);
  c.stop();
  c.after(60_000);
  assert.equal(c.ended(), 0);
  // What was held before has nothing to do with the next one.
  c.start(5000);
  c.hold();
  c.start(1000);
  c.after(1000);
  assert.equal(c.ended(), 1);
});
