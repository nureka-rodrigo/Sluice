import { test } from "node:test";
import assert from "node:assert/strict";
import { keepsNativeMenu } from "./contextMenu.ts";

test("context_menu_is_hidden_on_ordinary_content", () => {
  for (const tagName of ["DIV", "TD", "TR", "SPAN", "BUTTON", "CANVAS", "svg", "BODY"]) {
    assert.equal(keepsNativeMenu({ tagName }), false, tagName);
  }
  assert.equal(keepsNativeMenu(null), false);
});

test("context_menu_stays_in_text_fields", () => {
  assert.equal(keepsNativeMenu({ tagName: "INPUT", type: "search" }), true);
  assert.equal(keepsNativeMenu({ tagName: "input", type: "text" }), true);
  assert.equal(keepsNativeMenu({ tagName: "INPUT", type: "" }), true);
  assert.equal(keepsNativeMenu({ tagName: "TEXTAREA" }), true);
  assert.equal(keepsNativeMenu({ tagName: "DIV", isContentEditable: true }), true);
});

test("context_menu_is_hidden_on_non_text_inputs", () => {
  for (const type of ["checkbox", "radio", "button", "range", "color", "file"]) {
    assert.equal(keepsNativeMenu({ tagName: "INPUT", type }), false, type);
  }
});
