import { test } from "node:test";
import assert from "node:assert/strict";
import { keepPlaces, sparkLine, tableRows } from "./table.ts";

const claim = (app: string, weight: number) => ({ app, name: app.toUpperCase(), weight, shut: false });
const used = (app: string, down: number, up = 0) => ({ app, name: app.toUpperCase(), down, up });

test("the table has every app that is on the network, limited, or was busy today, each once", () => {
  const rows = tableRows([claim("a", 5)], [{ app: "a", name: "A" }, { app: "idle", name: "IDLE" }], [used("a", 100, 20), used("gone", 7)]);
  assert.deepEqual(rows, [
    { app: "a", name: "A", weight: 5, today: 120 },
    { app: "gone", name: "GONE", weight: 0, today: 7 },
    { app: "idle", name: "IDLE", weight: 0, today: 0 },
  ]);
});

test("busiest now comes first, then what used most today, and the rest row last", () => {
  const rows = tableRows([claim("b", 1), claim("a", 9)], [], [used("", 1e9), used("c", 5), used("d", 50)]);
  assert.deepEqual(rows.map((r) => r.app), ["a", "b", "d", "c", ""]);
  assert.equal(rows[4].name, "Other apps");
});

test("what was used today is not known until it has been read", () => {
  assert.equal(tableRows([claim("a", 5)], [], null)[0].today, null);
});

test("while the user is at the rows they keep their places, and new ones go below", () => {
  assert.deepEqual(keepPlaces(["a", "b", "c"], ["c", "x", "a"]), ["a", "c", "x"]);
  assert.deepEqual(keepPlaces([], ["b", "a"]), ["b", "a"]);
});

test("a spark line runs from edge to edge, on the scale it is given", () => {
  const box = { width: 100, height: 20 };
  assert.equal(sparkLine([0, 5, 10], 3, box, 10), "M0,20L50,10L100,0");
  assert.equal(sparkLine([0, 0], 2, box, 0), "M0,20L100,20", "no traffic is a line along the bottom");
});

test("a spark line with less to show ends at the same place and starts later", () => {
  const box = { width: 100, height: 20 };
  assert.equal(sparkLine([5, 10], 3, box, 10), "M50,10L100,0");
  assert.equal(sparkLine([4], 3, box, 8), "M100,10");
  assert.equal(sparkLine([], 3, box, 8), "");
});
