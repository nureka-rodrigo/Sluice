import { test } from "node:test";
import assert from "node:assert/strict";
import { dropoutText, hostPingText, hourSeries, lossText, lostMinutes, msText } from "./ping.ts";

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
