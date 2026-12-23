import { test } from "node:test";
import assert from "node:assert/strict";
import { dropoutText, hostPingText, hourSeries, hourText, links, lossText, lostMinutes, minuteText, msText, pingSign } from "./ping.ts";

const minute = (at: number, sent: number, lost: number, sum_ms: number) => ({ at, sent, lost, sum_ms });

test("loss and the last hour", () => {
  assert.equal(lossText([]), null);
  assert.equal(lossText([minute(0, 12, 0, 0)]), "0%");
  assert.equal(lossText([minute(0, 12, 3, 0), minute(60, 12, 3, 0)]), "25%");
  assert.equal(lossText([minute(0, 1000, 1, 0)]), "under 1%");
  const series = hourSeries([minute(3540, 12, 2, 200), minute(0, 12, 0, 120), minute(-60, 1, 0, 9)], 3599);
  assert.equal(series.length, 60);
  assert.equal(series[59], 20);
  assert.equal(series[0], 10);
  assert.equal(series[1], 0);
  assert.deepEqual(lostMinutes([minute(3540, 12, 2, 0), minute(0, 12, 1, 0), minute(60, 12, 0, 0)], 3599), [59, 0]);
});

test("a ping and a dropout in words", () => {
  assert.equal(msText(null), "no answer");
  assert.match(dropoutText({ from: 0, to: 10, side: "unknown" }), /for 15 s\. The internet did not answer\.$/);
  assert.equal(msText(0), "1 ms");
  assert.match(dropoutText({ from: 100, to: 120, side: "local" }), /for 25 s\. Your router did not answer either\.$/);
  assert.match(dropoutText({ from: 0, to: 600, side: "beyond" }), /for 10 min\. Your router answered, the internet did not\.$/);
});

test("a connection's ping button", () => {
  assert.equal(hostPingText(undefined), "Ping");
  assert.equal(hostPingText("wait"), "Pinging…");
  assert.equal(hostPingText(null), "No answer");
  assert.equal(hostPingText("failed"), "Could not ping");
  assert.equal(hostPingText(24), "24 ms");
});

test("the line is broken where the answers end", () => {
  const at = (router_ms: number | null, internet_ms: number | null) => links({ at: 1, router_ms, internet_ms }, false);
  assert.deepEqual(at(2, 14), { router: "whole", internet: "whole" });
  assert.deepEqual(at(2, null), { router: "whole", internet: "broken" });
  assert.deepEqual(at(null, null), { router: "broken", internet: "unknown" });
  assert.deepEqual(at(null, 14), { router: "whole", internet: "whole" }, "a router that keeps silent still lets the answers through");
  assert.deepEqual(links({ at: 1, router_ms: 2, internet_ms: null }, true), { router: "whole", internet: "unknown" }, "a network that lets no ping through");
  assert.deepEqual(links(null, false), { router: "unknown", internet: "unknown" });
});

test("the last hour in words", () => {
  assert.equal(hourText([]), "Nothing measured yet");
  assert.equal(hourText([minute(0, 12, 0, 120), minute(60, 12, 0, 240)]), "15 ms on average, none lost");
  assert.equal(hourText([minute(0, 12, 6, 60)]), "10 ms on average, 50% lost");
  assert.equal(hourText([minute(0, 12, 12, 0)]), "No answer");
});

test("one minute of the hour in words", () => {
  const list = [minute(3540, 12, 2, 200), minute(3480, 12, 0, 120), minute(3420, 12, 12, 0)];
  // 24 hours whatever the PC is set to, as everywhere in Sluice.
  const two = (n: number) => String(n).padStart(2, "0");
  const clock = (at: number) => `${two(new Date(at * 1000).getHours())}:${two(new Date(at * 1000).getMinutes())}`;
  assert.equal(minuteText(list, 59, 3599), `${clock(3540)}: 20 ms, 2 of 12 lost`);
  assert.equal(minuteText(list, 58, 3599), `${clock(3480)}: 10 ms`);
  assert.equal(minuteText(list, 57, 3599), `${clock(3420)}: no answer`);
  assert.equal(minuteText(list, 3, 3599), `${clock(180)}: not measured`);
});

test("the folded bank has room for a word or two about the line", () => {
  const answers = (router_ms: number | null, internet_ms: number | null) => ({ at: 0, router_ms, internet_ms });
  const on = { on: true, last: answers(2, 13), unanswered: false, minutes: [], dropouts: [] };
  assert.equal(pingSign(null), null);
  assert.equal(pingSign({ ...on, on: false }), "Off");
  assert.equal(pingSign(on), "13 ms");
  assert.equal(pingSign({ ...on, last: answers(2, null) }), "no answer");
  assert.equal(pingSign({ ...on, last: null }), "On");
  // A network that lets no ping through says nothing about the line.
  assert.equal(pingSign({ ...on, last: answers(2, null), unanswered: true }), "On");
});
