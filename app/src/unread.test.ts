import { test } from "node:test";
import assert from "node:assert/strict";
import { NOTHING_READ, parseRead, readAll, readOne, startReading, unread } from "./unread.ts";
import type { Alert } from "./types";

const DAY = 86_400;
const alert = (id: number, at = 1_000_000 + id): Alert => ({ id, at, kind: "new_app", app: `C:\\${id}.exe`, name: `App ${id}`, bytes: 0 }) as Alert;
const ids = (list: Alert[]) => list.map((a) => a.id);

test("an alert is unread until it was put away or the log was opened", () => {
  const all = [alert(4), alert(3), alert(2)];
  assert.deepEqual(ids(unread(all, NOTHING_READ)), [4, 3, 2]);
  const one = readOne(NOTHING_READ, alert(3), all);
  assert.deepEqual(ids(unread(all, one)), [4, 2]);
  const none = readAll(one, all);
  assert.deepEqual(unread(all, none), []);
  assert.deepEqual(ids(unread([alert(5), ...all], none)), [5]);
});

test("opening the log again changes nothing, so whoever follows the record is not told", () => {
  const all = [alert(4), alert(3)];
  const once = readAll(NOTHING_READ, all);
  assert.equal(readAll(once, all), once);
  assert.equal(readAll(once, []), once);
  assert.notEqual(readAll(once, [alert(5), ...all]), once);
  const one = readOne(once, alert(5), [alert(5), ...all]);
  assert.deepEqual(readAll(one, [alert(5), ...all]), { below: 5, ids: [] }, "with nothing left over");
});

test("what is remembered does not grow with every alert that ever was", () => {
  let read = NOTHING_READ;
  for (let id = 1; id <= 500; id++) read = readOne(read, alert(id), [alert(id), alert(id - 1)]);
  assert.ok(read.ids.length <= 2);
  assert.deepEqual(ids(unread([alert(501), alert(500)], read)), [501]);
});

test("the first time, only the last day counts as news", () => {
  const now = 2_000_000;
  const all = [alert(9, now - 60), alert(8, now - DAY + 60), alert(7, now - DAY - 60), alert(2, now - 9 * DAY)];
  assert.deepEqual(ids(unread(all, startReading(all, now)!)), [9, 8]);
  // An empty list may only mean that the service has not answered yet, so nothing starts with it.
  assert.equal(startReading([], now), null);
});

test("what was saved is read back, and damage counts as nothing saved", () => {
  const read = readOne(NOTHING_READ, alert(3), [alert(4), alert(3)]);
  assert.deepEqual(parseRead(JSON.stringify(read)), read);
  for (const bad of [null, "", "{", "[]", '{"below":"x","ids":[]}', '{"below":1,"ids":["2"]}', '{"below":1}']) {
    assert.equal(parseRead(bad), null, String(bad));
  }
});
