// What the network is doing now, app by app: for the Now screen, and in small for the tray's popup.
import { createMemo } from "solid-js";
import { filterApps } from "./filter";
import { cutOff } from "./gateStore";
import { limits } from "./limitsStore";
import { sumRates } from "./live";
import { connected, snap, water } from "./liveStore";
import { plainName } from "./names";
import type { Claim } from "./picture/lanes";
import { liveScene } from "./picture/scene";
import { moved, type Stream } from "./picture/streams";
import { query } from "./place";

/** Seconds of the past on show. */
export const SPAN_S = 75;

export const newest = () => water().at[water().at.length - 1] ?? 0;
/** Those that fit what is typed into Find. */
export const found = <T extends { app: string; name: string }>(apps: T[]) => filterApps(apps, query());

/** `span` is how many seconds of the past the picture shows. */
export function createNow(span = SPAN_S) {
  const streams = createMemo(() => new Map<string, Stream>(connected() ? water().streams.map((s) => [s.app, s]) : []));
  const rates = createMemo(() => new Map(snap().apps.map((a) => [a.app, a.rate])));
  const sums = createMemo(() => sumRates(snap().apps));
  const scene = createMemo(() => liveScene(water(), span));

  /** Every app that has a place in the picture: those with traffic in sight, and those kept from having any. */
  const onNetwork = createMemo<Claim[]>(() => {
    if (!connected()) return [];
    const { at } = water();
    const list = new Map<string, Claim>();
    for (const s of streams().values()) {
      const weight = moved(at, s, newest() - SPAN_S);
      if (weight > 0) list.set(s.app, { app: s.app, name: plainName(s.app, s.name), weight, shut: cutOff() });
    }
    for (const r of limits()?.rules ?? []) {
      if (!r.blocked || !r.active) continue;
      list.set(r.app, { app: r.app, name: plainName(r.app, r.name), weight: list.get(r.app)?.weight ?? 0, shut: true });
    }
    return [...list.values()];
  });
  const claims = createMemo(() => found(onNetwork()));

  return { streams, rates, sums, scene, onNetwork, claims };
}

export const appsText = (n: number) => `${n} ${n === 1 ? "app" : "apps"} on the network`;
