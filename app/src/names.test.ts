import { test } from "node:test";
import assert from "node:assert/strict";
import { plainName } from "./names.ts";

test("Windows' own parts go by a name people know, and apps by their own", () => {
  assert.equal(plainName("C:\\Windows\\System32\\SVCHOST.EXE", "Host Process for Windows Services"), "Windows services");
  assert.equal(plainName("system", "System"), "Windows system");
  assert.equal(plainName("", "Other"), "Other apps");
  assert.equal(plainName("c:\\a.exe", "Some App"), "Some App");
});

test("traffic whose program had gone before it could be told is no program called Unknown", () => {
  assert.equal(plainName("unknown", "Unknown"), "Unknown program");
});
