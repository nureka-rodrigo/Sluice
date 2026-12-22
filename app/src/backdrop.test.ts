import assert from "node:assert/strict";
import { test } from "node:test";
import { backdropClose } from "./backdrop.ts";

test("only a press and release on the backdrop closes a dialog", () => {
  const dialog = {} as EventTarget;
  const inside = {} as EventTarget;
  let closed = 0;
  const on = backdropClose(() => (closed += 1));
  const press = (target: EventTarget) => on.onPointerDown({ target, currentTarget: dialog });
  const click = (target: EventTarget) => on.onClick({ target, currentTarget: dialog });
  press(inside);
  click(dialog); // a selection dragged out
  press(dialog);
  click(inside);
  press(inside);
  click(inside);
  assert.equal(closed, 0);
  press(dialog);
  click(dialog);
  assert.equal(closed, 1);
});
