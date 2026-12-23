// What the day and the month came to, along the bottom of Now. Each opens the screen it belongs to.
import { createMemo, For, onCleanup, onMount } from "solid-js";
import { formatBytes, formatClock, formatRate } from "./format";
import { firstOfMonth, midnight, monthQuery, totals } from "./historyData";
import { showTime } from "./historyStore";
import { connected, snap } from "./liveStore";
import { msText } from "./ping";
import { followPing, ping } from "./pingStore";
import { go, showSetting, type Screen } from "./place";
import { planStatus, readPlanStatus } from "./planStore";
import { rateUnit } from "./rateUnitStore";
import { halfHourAt } from "./scrubberData";
import type { SettingId } from "./settingList";
import type { HistoryReply } from "./types";
import { createHistory } from "./useHistory";

const PLAN_EVERY_MS = 30_000;

interface Fact {
  what: string;
  value: string;
  opens: Screen;
  /** Sets that screen to what the number is about. */
  first?: () => void;
  /** The setting it is about, where that is what it opens. */
  setting?: SettingId;
}

export default function Facts(props: { today: HistoryReply | null }) {
  followPing();
  onMount(() => {
    void readPlanStatus();
    const timer = setInterval(() => void readPlanStatus(), PLAN_EVERY_MS);
    onCleanup(() => clearInterval(timer));
  });
  // A plan says more about the month than its sum, so the sum is only read without one.
  const month = createHistory(() => (connected() && planStatus() === null ? { key: "month", build: monthQuery } : null));

  const facts = createMemo<Fact[]>(() => {
    const list: Fact[] = [];
    const add = (what: string, value: string | null, opens: Screen, first?: () => void) => value !== null && list.push({ what, value, opens, first });
    const sum = (reply: HistoryReply | null) => {
      if (reply === null) return null;
      const { up, down } = totals(reply);
      return formatBytes(up + down);
    };
    const plan = planStatus();
    const answer = ping()?.on ? ping()!.last : null;
    const { down, up } = snap().peak_today;
    const peak = down.bps >= up.bps ? down : up;
    add("Used today", sum(props.today), "history", () => showTime("24h", { from: midnight(new Date()), to: null }));
    if (plan) list.push({ what: "Plan", value: `${formatBytes(plan.up + plan.down)} of ${formatBytes(plan.allowance)}`, opens: "settings", setting: "plan" });
    else add("This month", sum(month.data()), "history", () => showTime("30d", { from: firstOfMonth(new Date()), to: null }));
    if (answer) list.push({ what: "Ping", value: msText(answer.internet_ms), opens: "connections", setting: "ping" });
    add("Connections", connected() && snap().unix_ms > 0 ? String(snap().connections.total) : null, "connections");
    add("Peak today", peak.bps > 0 ? `${formatRate(peak.bps, rateUnit())}, ${formatClock(peak.unix_ms)}` : null, "history", () =>
      showTime("24h", halfHourAt(peak.unix_ms / 1000, Date.now() / 1000)),
    );
    return list;
  });
  // By what they are about, so that a new number does not make a new button under the pointer.
  const kinds = createMemo(() => facts().map((f) => f.what), [], { equals: (a, b) => a.join() === b.join() });
  const fact = (what: string) => facts().find((f) => f.what === what);

  return (
    <div class="facts">
      <For each={kinds()}>
        {(what) => (
          <button
            type="button"
            class="fact"
            onClick={() => {
              const f = fact(what);
              f?.first?.();
              if (f?.setting) showSetting(f.setting);
              else go(f?.opens ?? "history");
            }}
          >
            <span>{what}</span> <span class="fact__value flow">{fact(what)?.value}</span>
          </button>
        )}
      </For>
    </div>
  );
}
