import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { BLOCK_HINT, blockDidNothing, blockNewHelper, capDidNothing, capFromField, capFromSlider, capRefusal, capText, capToField, changeFailed, lockdownFailed, lockdownText, limitable, limitOf, limitsNote, onOff, programOf, promptFailed, promptHelper, sliderFromCap, STOPPED_NOTE, whyNever, withLimited, profileHelper, profileNameRefusal } from "./limits.ts";
import type { AppStat, LimitsReply, LimitStatus } from "./types";

function rule(app: string, extra: Partial<LimitStatus> = {}): LimitStatus {
  return { app, name: "A", blocked: true, up_bps: null, active: true, cap_active: false, ...extra };
}

function reply(...rules: LimitStatus[]): LimitsReply {
  return { rules, prompt: true, problem: null, cap_problem: null };
}

const steam: AppStat = {
  app: "c:\\steam.exe",
  name: "Steam",
  pids: [1],
  rate: { up_bps: 1, down_bps: 2 },
  total: { up: 3, down: 4 },
};

test("only an ordinary program path that is not on the never list is limitable", () => {
  for (const ok of ["c:\\games\\x.exe", "D:\\Program Files (x86)\\a-b\\c.d.exe"]) {
    assert.equal(limitable(ok), true, ok);
  }
  for (const bad of [
    "system",
    "unknown",
    "",
    "c:",
    "c:\\",
    "c:\\dir\\",
    "\\\\server\\share\\x.exe",
    "c:\\windows\\system32\\svchost.exe",
    "c:\\sluice\\SluiceD.exe",
    "c:\\a\\sluice-app.exe",
    "c:\\a\\sluice.exe",
    "c:\\a\\svchost.exe.",
    "c:\\a\\svchost.exe ",
    "c:\\a\\svchost.exe::$data",
    "c:\\a\\..\\b.exe",
    "c:\\a.exe\" prompt off \"",
    "c:\\a\r\n.exe",
    `c:\\${"a".repeat(1025)}.exe`,
  ]) {
    assert.equal(limitable(bad), false, JSON.stringify(bad));
  }
});

test("on Linux the system and Sluice itself are never limited", () => {
  for (const ok of ["/usr/lib/firefox/firefox", "/home/nimal/My Apps/Obsidian.AppImage", "/home/nimal/sudo", "/usr/local/bin/systemd"]) {
    assert.equal(limitable(ok), true, ok);
  }
  for (const bad of ["/", "/usr/bin/", "/usr//bin/curl", "/usr/../curl", "/a\nb", "/usr/bin/sluiced", "/lib/systemd/systemd-networkd", "/usr/bin/sudo"]) {
    assert.equal(limitable(bad), false, JSON.stringify(bad));
  }
  assert.match(whyNever("/usr/sbin/NetworkManager")!, /get online/);
  assert.match(whyNever("/usr/bin/sluice-app")!, /Sluice itself/);
  assert.equal(whyNever("/usr/bin/curl"), null);
});

test("the service and the window agree on what a Linux system needs", () => {
  const rust = readFileSync(new URL("../../crates/sluice-core/src/limit.rs", import.meta.url), "utf8");
  const list = /const NEEDED: \[&str; \d+\] = \[([^\]]*)\]/.exec(rust)![1];
  const names = [...list.matchAll(/"([^"]+)"/g)].map((m) => m[1]);
  assert.ok(names.length > 20);
  for (const name of names) assert.equal(limitable(`/usr/bin/${name}`), false, name);
});

test("a Linux path loses its version and keeps its case", () => {
  assert.equal(programOf("/home/a/.config/app-1.0.9/App"), "/home/a/.config/app-*/App");
  assert.equal(programOf("/usr/bin/python3.12"), "/usr/bin/python3.12");
});

test("limited apps are listed even without traffic", () => {
  const idle = "c:\\idle.exe";
  const apps = [steam];
  const rows = withLimited(apps, reply(rule(steam.app), rule(idle, { name: "Idle" })));
  assert.deepEqual(rows, [
    steam,
    { app: idle, name: "Idle", pids: [], rate: { up_bps: 0, down_bps: 0 }, total: { up: 0, down: 0 } },
  ]);
  assert.equal(rows[0], steam);
  assert.equal(withLimited(apps, null), apps);
  assert.equal(withLimited(apps, reply()), apps);
});

test("the limit of one app", () => {
  const r = rule(steam.app);
  assert.equal(limitOf(reply(r), steam.app), r);
  assert.equal(limitOf(reply(r), "c:\\other.exe"), undefined);
  assert.equal(limitOf(null, steam.app), undefined);
});

const capped = { blocked: false, active: false, up_bps: 250_000, cap_active: true };

test("the header counts limits and never counts one that is off", () => {
  assert.equal(limitsNote(null), null);
  assert.equal(limitsNote(reply()), null);
  assert.equal(limitsNote(reply(rule("a"), rule("b"), rule("c", capped))), "2 blocked, 1 capped");
  assert.equal(limitsNote(reply(rule("a", { active: false }))), "1 not in effect");
  assert.equal(limitsNote(reply(rule("a", { ...capped, cap_active: false }))), "1 not in effect");
  // A block leaves nothing for its cap to hold back, so the numbers add up to the limits there are.
  assert.equal(limitsNote(reply(rule("a", { up_bps: 8_000, cap_active: true }))), "1 blocked");
  // Both kinds off is one app that is not in effect.
  assert.equal(limitsNote(reply(rule("a", { active: false, up_bps: 8_000 }))), "1 not in effect");
});

test("a cap in words", () => {
  assert.equal(capText(250_000, "bits"), "2 Mbps");
  assert.equal(capText(8_000, "bits"), "64 Kbps");
  assert.equal(capText(312_500, "bits"), "2.5 Mbps");
  assert.equal(capText(250_000, "bytes"), "250 KB/s");
  // A cap is shown as it was set, not rounded to one decimal.
  assert.equal(capText(156_250, "bits"), "1.25 Mbps");
  assert.equal(capText(1_250_000_000, "bits"), "10 Gbps");
  assert.equal(capText(1_250_000, "bytes"), "1.25 MB/s");
  assert.equal(capText(140_625, "bits"), "1.125 Mbps");
});

test("a cap that is refused says why", () => {
  assert.equal(capRefusal("2", "bits"), null);
  for (const text of ["2,5", "1,000", ",5", "2,"]) {
    assert.equal(capRefusal(text, "bits"), "Use a full stop for decimals and no commas, as in 2.5.", text);
  }
  for (const text of ["", "abc", "-1", "1e9"]) assert.equal(capRefusal(text, "bits"), "Type a number.", text);
  assert.equal(capRefusal("0.01", "bits"), "Too low. The lowest cap is 64 Kbps.");
  assert.equal(capRefusal("20000", "bits"), "Too high. The highest cap is 10 Gbps.");
  assert.equal(capRefusal("2000", "bytes"), "Too high. The highest cap is 1.25 GB/s.");
});

test("the number field takes Mbps or MB/s", () => {
  assert.equal(capFromField("2", "bits"), 250_000);
  assert.equal(capFromField(" 0.064 ", "bits"), 8_000);
  assert.equal(capFromField("0.25", "bytes"), 250_000);
  for (const bad of ["", "abc", "0", "-1", "0.01", "1e9", "20000"]) {
    assert.equal(capFromField(bad, "bits"), null, bad);
  }
  assert.equal(capToField(250_000, "bits"), "2");
  assert.equal(capToField(8_000, "bits"), "0.064");
  for (const preset of [32_000, 125_000, 250_000, 625_000, 1_250_000]) {
    for (const unit of ["bits", "bytes"] as const) {
      assert.equal(capFromField(capToField(preset, unit), unit), preset);
    }
  }
});

test("the slider runs from the lowest cap to 1 Gbps", () => {
  assert.equal(capFromSlider(0), 8_000);
  assert.equal(capFromSlider(1000), 125_000_000);
  assert.equal(sliderFromCap(capFromSlider(500)), 500);
  assert.equal(sliderFromCap(1_250_000_000), 1000);
  assert.equal(sliderFromCap(0), 0);
});

test("a cap that did not take says why", () => {
  const app = "c:\\a.exe";
  const off = rule(app, { ...capped, cap_active: false });
  assert.equal(capDidNothing(reply(rule(app, capped)), app), null);
  assert.equal(capDidNothing(reply(off), app), "Cap is not in effect.");
  assert.equal(capDidNothing({ ...reply(off), cap_problem: "off" }, app), "off");
  assert.equal(capDidNothing(reply(rule(app)), app), null);
  assert.equal(capDidNothing(null, app), null);
});

test("what a failed change says", () => {
  assert.equal(changeFailed("Steam", "block", { result: "done" }), null);
  assert.equal(changeFailed("Steam", "block", { result: "cancelled" }), "Block was cancelled.");
  assert.equal(changeFailed("Steam", "unblock", { result: "cancelled" }), "Unblock was cancelled.");
  assert.equal(changeFailed("Steam", "cap", { result: "cancelled" }), "Cap was cancelled.");
  assert.equal(changeFailed("Steam", "uncap", { result: "cancelled" }), "Removing the cap was cancelled.");
  assert.equal(changeFailed("Steam", "block", { result: "failed", code: 2 }), "Could not block Steam (code 2).");
  assert.equal(changeFailed("Steam", "unblock", { result: "failed", code: 1 }), "Could not unblock Steam (code 1).");
  assert.equal(changeFailed("a", "cap", { result: "failed", code: 1 }), "Could not cap a (code 1).");
  assert.equal(changeFailed("a", "uncap", { result: "failed", code: 1 }), "Could not remove the cap on a (code 1).");
  assert.equal(changeFailed("Steam", "cap", { result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.");

  assert.equal(promptFailed({ result: "done" }), null);
  assert.equal(promptFailed({ result: "cancelled" }), "The change was cancelled.");
  assert.equal(promptFailed({ result: "failed", code: 1 }), "Could not change the setting (code 1).");
  assert.equal(promptFailed({ result: "no_daemon_exe" }), "Sluice cannot find sluiced.exe.");
});

test("a block that did not take says why", () => {
  const app = "c:\\a.exe";
  assert.equal(blockDidNothing(reply(rule(app)), app), null);
  assert.equal(blockDidNothing(reply(rule(app, { active: false })), app), "Block is not in effect.");
  const off = { ...reply(rule(app, { active: false })), problem: "Windows Firewall is off, so blocks do not work." };
  assert.equal(blockDidNothing(off, app), off.problem);
  // The service stopped answering: nothing is known.
  assert.equal(blockDidNothing(null, app), null);
});

test("the fixed texts", () => {
  assert.equal(BLOCK_HINT, "Cuts this program off. Windows still does name lookups and background downloads for it.");
  assert.equal(STOPPED_NOTE, "Blocked and capped apps stay limited while the service is stopped.");
  assert.equal(promptHelper(true), "Windows asks before any block or cap is added or removed.");
  assert.equal(promptHelper(false), "Any program you run can change blocks and caps.");
  for (const text of [BLOCK_HINT, STOPPED_NOTE, promptHelper(true), promptHelper(false)]) {
    assert.ok(!text.includes(";"), text);
  }
});

test("a lockdown says whether it holds", () => {
  const of = (chosen: boolean | null, rules: "off" | "partial" | "on", problem: string | null = null) =>
    lockdownText({ chosen, rules, problem });
  assert.equal(of(false, "off"), null);
  assert.equal(of(null, "off"), null);
  assert.equal(of(true, "on"), "All network access is cut off.");
  // The service is stopped, and the rules still stand.
  assert.equal(of(null, "on"), "All network access is cut off.");
  assert.equal(of(true, "off"), "You cut off the network, but it is not in effect.");
  assert.equal(of(false, "on"), "The network is still cut off.");
  assert.equal(of(false, "partial"), "Part of your network access is cut off.");
  assert.equal(of(true, "on", "off"), "You cut off the network, but it may not be in effect.");
  assert.equal(of(false, "on", "off"), "The network may still be cut off.");
  assert.equal(lockdownFailed(false, { result: "failed", code: 1 }), "Could not restore the network (code 1).");
});

test("blocking new programs says when it starts", () => {
  const now = new Date(2026, 0, 5, 9, 0);
  assert.ok(!blockNewHelper(null, now).includes("Starts"));
  const from = new Date(2026, 0, 6, 14, 5).getTime() / 1000;
  assert.ok(blockNewHelper(from, now).endsWith("Programs seen before then are allowed."));
});

test("a profile's name and line", () => {
  assert.equal(profileNameRefusal("Phone hotspot"), null);
  for (const bad of ["", 'a"b', "a\\b", "a\tb", "x".repeat(41)]) assert.notEqual(profileNameRefusal(bad), null, bad);
  assert.equal(profileHelper({ name: "H", apps: 0, network: null }, "Wi-Fi"), "No limits.");
  assert.equal(
    profileHelper({ name: "H", apps: 1, network: "Wi-Fi" }, "Wi-Fi"),
    "Limits 1 program. Switches on when you join Wi-Fi, where you are now.",
  );
  assert.equal(profileHelper({ name: "H", apps: 3, network: "Cafe" }, null), "Limits 3 programs. Switches on when you join Cafe.");
});


test("an app that is never limited says why, and only such an app", () => {
  assert.equal(whyNever("C:\\Program Files\\Google\\Chrome\\chrome.exe"), null);
  assert.match(whyNever("c:\\windows\\system32\\svchost.exe")!, /services/);
  assert.match(whyNever("system")!, /Windows itself/);
  assert.match(whyNever("c:\\program files\\sluice\\sluiced.exe")!, /Sluice itself/);
  assert.match(whyNever("unknown")!, /which program/);
  assert.match(whyNever("\\\\server\\share\\tool.exe")!, /drive of this PC/);
});

test("a setting that is not read yet is neither on nor off", () => {
  assert.equal(onOff(true), "On");
  assert.equal(onOff(false), "Off");
  assert.equal(onOff(undefined), null);
});

test("a program is the same in its next version's folder, as the service sees it", () => {
  for (const [a, b] of [
    ["c:\\u\\chat\\app-1.0.9\\chat.exe", "c:\\u\\chat\\app-1.0.10\\chat.exe"],
    ["c:\\p\\chrome\\131.0.6778.86\\a.exe", "c:\\p\\chrome\\132.0.1\\a.exe"],
    ["c:\\p\\tool\\v1.2.3\\a.exe", "c:\\p\\tool\\v1.3\\a.exe"],
    ["c:\\program files\\windowsapps\\v.app_1.2.3.0_x64__abc\\a.exe", "c:\\program files\\windowsapps\\v.app_1.3.0.0_x64__abc\\a.exe"],
  ]) {
    assert.equal(programOf(a), programOf(b), a);
  }
  for (const [a, b] of [
    ["c:\\x\\app-1.2\\a.exe", "c:\\y\\app-1.2\\a.exe"],
    ["c:\\x\\tool-1.2.exe", "c:\\x\\tool-1.3.exe"],
    ["c:\\apps\\studio 2\\s.exe", "c:\\apps\\studio 3\\s.exe"],
  ]) {
    assert.notEqual(programOf(a), programOf(b), a);
  }
  assert.equal(programOf("c:\\p\\platform\\4.18.24090.11-0\\a.exe"), "c:\\p\\platform\\*\\a.exe");
  assert.equal(programOf("\\\\10.0.0.5\\share\\1.2\\a.exe"), "\\\\10.0.0.5\\share\\*\\a.exe");
  assert.equal(programOf("system"), "system");
});

test("the limit of a program is found from the path of an older version too", () => {
  const [old, now] = ["c:\\p\\app-1.0.9\\a.exe", "c:\\p\\app-1.0.10\\a.exe"];
  const r = rule(now);
  assert.equal(limitOf(reply(r), old), r);
  // Its own comes first.
  const own = rule(old);
  assert.equal(limitOf(reply(r, own), old), own);
});
