import { test } from "node:test";
import assert from "node:assert/strict";
import { arrange, NO_LANES, SWAP_EVERY_S, type Claim, type Lanes } from "./lanes.ts";

const claim = (app: string, weight: number, shut = false): Claim => ({ app, name: app, weight, shut });
const order = (l: Lanes) => l.list.map((x) => x.app).join("");
const opts = { room: 8, now: 1000, hold: false, fresh: false };
const start = (claims: Claim[], more = {}) => arrange(NO_LANES, claims, { ...opts, fresh: true, ...more });
const neighboursDiffer = (l: Lanes) =>
  l.list.forEach((x, i) => i > 0 && assert.notEqual(x.shade, l.list[i - 1].shade, `${order(l)} at ${i}`));

test("the first look is sorted by traffic", () => {
  const l = start([claim("a", 1), claim("b", 9), claim("c", 5)]);
  assert.equal(order(l), "bca");
  neighboursDiffer(l);
});

test("neighbours change places only on a clear lead, one pair at a time, and not again at once", () => {
  let l = start([claim("a", 100), claim("b", 90), claim("c", 80)]);
  l = arrange(l, [claim("a", 100), claim("b", 120), claim("c", 80)], { ...opts, now: 1020 });
  assert.equal(order(l), "abc", "a fifth more is not enough");
  l = arrange(l, [claim("a", 100), claim("b", 200), claim("c", 900)], { ...opts, now: 1021 });
  assert.equal(order(l), "acb", "the pair with the clearest lead");
  const soon = arrange(l, [claim("a", 100), claim("b", 200), claim("c", 900)], { ...opts, now: 1022 });
  assert.equal(order(soon), "acb");
  l = arrange(l, [claim("a", 100), claim("b", 200), claim("c", 900)], { ...opts, now: 1021 + SWAP_EVERY_S });
  assert.equal(order(l), "cab");
});

test("nothing moves or leaves while the bank is pointed at, but there is room for one more", () => {
  let l = start([claim("a", 100), claim("b", 90)]);
  l = arrange(l, [claim("b", 900), claim("n", 5)], { ...opts, now: 1050, hold: true });
  assert.equal(order(l), "abn");
  l = arrange(l, [claim("b", 900), claim("n", 5)], { ...opts, now: 1051 });
  assert.equal(order(l), "bn");
});

test("a new app joins at the bottom, whatever it moves", () => {
  let l = start([claim("a", 100), claim("b", 90)]);
  l = arrange(l, [claim("a", 100), claim("b", 90), claim("n", 5000)], { ...opts, now: 1001 });
  assert.equal(order(l), "abn");
  neighboursDiffer(l);
});

test("a blocked app keeps its place while its traffic runs out", () => {
  let l = start([claim("a", 100), claim("b", 90), claim("c", 50)]);
  for (let s = 0; s < 100; s += 10) {
    l = arrange(l, [claim("a", 0, true), claim("b", 90), claim("c", 50)], { ...opts, now: 1010 + s });
  }
  assert.equal(order(l), "abc");
  l = arrange(l, [claim("a", 0), claim("b", 90), claim("c", 50)], { ...opts, now: 1200 });
  assert.equal(order(l), "bc", "and leaves once it is neither blocked nor heard of");
});

test("apps blocked long ago take what room is left, below those with traffic", () => {
  const l = start([claim("x", 0, true), claim("a", 10), claim("y", 0, true), claim("b", 20)], { room: 3 });
  assert.equal(order(l), "bax");
});

test("with every lane taken, a busier app takes the place of the quietest", () => {
  let l = start([claim("a", 100), claim("b", 50), claim("c", 10)], { room: 2 });
  assert.equal(order(l), "ab");
  l = arrange(l, [claim("a", 100), claim("b", 50), claim("c", 55)], { ...opts, room: 2, now: 1020 });
  assert.equal(order(l), "ab", "not for a small lead");
  l = arrange(l, [claim("a", 100), claim("b", 50), claim("c", 70)], { ...opts, room: 2, now: 1021 });
  assert.equal(order(l), "ac");
});

test("less room lets the quietest go at once", () => {
  let l = start([claim("a", 100), claim("b", 5), claim("c", 50)]);
  assert.equal(order(l), "acb");
  l = arrange(l, [claim("a", 100), claim("b", 5), claim("c", 50)], { ...opts, room: 2, hold: true });
  assert.equal(order(l), "ac");
});

test("an app keeps its shade, also when it comes back, unless a neighbour has it", () => {
  let l = start([claim("a", 100), claim("b", 90), claim("c", 80), claim("d", 70)]);
  const shades = new Map(l.list.map((x) => [x.app, x.shade]));
  // An hour in which apps grow, shrink, leave after some minutes and come back.
  let seed = 7;
  const random = () => (seed = (seed * 9301 + 49297) % 233280) / 233280;
  let was = order(l);
  const before = new Map(shades);
  const apps = ["a", "b", "c", "d", "e", "f", "g"].map((app) => ({ app, weight: 100, there: true }));
  for (let s = 0; s < 3600; s++) {
    for (const x of apps) {
      x.weight = Math.min(5000, Math.max(5, x.weight * Math.exp((random() - 0.5) * 0.2)));
      if (random() < (x.there ? 1 / 400 : 1 / 90)) x.there = !x.there;
    }
    l = arrange(l, apps.filter((x) => x.there).map((x) => claim(x.app, x.weight)), { ...opts, now: 2000 + s });
    neighboursDiffer(l);
    const changed = l.list.filter((x) => before.has(x.app) && before.get(x.app) !== x.shade).length;
    assert.ok(changed <= (order(l) === was ? 0 : 2), `${was} to ${order(l)} changed ${changed} shades`);
    for (const x of l.list) before.set(x.app, x.shade);
    was = order(l);
  }
  l = start([claim("a", 100), claim("b", 90)]);
  const own = l.list[1].shade;
  l = arrange(l, [claim("a", 100)], { ...opts, now: 1100 });
  l = arrange(l, [claim("a", 100), claim("b", 1)], { ...opts, now: 1200 });
  assert.equal(l.list[1].shade, own);
});

test("while the order holds, the list stays the same object, so rows are not built again", () => {
  const l = start([claim("a", 100), claim("b", 90)]);
  const next = arrange(l, [claim("a", 120), claim("b", 85)], { ...opts, now: 1001 });
  assert.equal(next.list, l.list);
});

test("a chosen app has a lane, however little it moved", () => {
  const five = (more = {}) => [claim("a", 900), claim("b", 300), claim("c", 100), claim("d", 30), { ...claim("e", 10), ...more }];
  const chosen = five({ must: true });
  assert.equal(order(start(chosen, { room: 3 })), "abe");
  assert.equal(order(start(five({ must: true, weight: 0 }), { room: 3 })), "abe", "even without any traffic");
  // Chosen later, it takes the place of the quietest at once, even while the bank is pointed at.
  let l = start(five(), { room: 3 });
  assert.equal(order(l), "abc");
  l = arrange(l, chosen, { ...opts, room: 3, now: 1001, hold: true });
  assert.equal(order(l), "abe");
  for (let now = 1002; now < 1060; now += 5) l = arrange(l, chosen, { ...opts, room: 3, now });
  assert.equal(order(l), "abe", "and keeps it against busier ones");
  l = arrange(l, five(), { ...opts, room: 3, now: 1100 });
  assert.equal(order(l), "abc", "until it is not chosen any more");
});
