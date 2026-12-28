// A made-up PC that answers like Sluice's own backend, for looking at the app in a plain browser.
// Traffic is a function of time and of the limits set so far, so the live numbers, the last
// minutes and the history all tell the same story. Development only: none of it is shipped.
import { countryFiles } from "./countries.ts";
import type {
  Alert,
  Connection,
  ConnectionsFrame,
  DaemonStatus,
  HistoryQuery,
  HistoryReply,
  LimitChange,
  LimitsReply,
  LimitStatus,
  PlanStatus,
  Prefs,
  Profile,
  Quota,
  RecentReply,
  Schedule,
  ServiceState,
  Snapshot,
  TrafficQuery,
  TrafficReply,
} from "../types";
import { PROGRAMS, type Flow, type Program } from "./programs.ts";

/** What `answer` gives for a command it does not know. */
export const NO_ANSWER = Symbol("no answer");

/** States to look at, picked with `?demo=` in the address. */
export type Scene = "busy" | "quiet" | "fresh" | "not_installed" | "stopped" | "mismatch" | "cutoff" | "cutoff_stopped" | "update" | "no_history";

const HOUR = 3600;
const DAY = 86_400;
/** So many of the last seconds are known one by one. */
const LIVE_S = 360;
/** Bytes per second in one Mbps. */
const MBPS = 125_000;

const frac = (t: number) => t - Math.floor(t);
/** A smooth, never quite repeating line between 0 and 1. */
function noise(seed: number, t: number): number {
  const at = (k: number) => frac(Math.sin(k * 12.9898 + seed * 78.233) * 43758.5453);
  const i = Math.floor(t);
  const f = t - i;
  return at(i % 9973) + (at((i + 1) % 9973) - at(i % 9973)) * f * f * (3 - 2 * f);
}

interface Rule extends Omit<LimitStatus, "active" | "cap_active" | "waiting"> {
  schedule: Schedule | null;
  quota: Quota | null;
}

/** What held from some time on, so that a change does not rewrite the past. */
interface Since {
  from: number;
  blocked: boolean;
  up: number | null;
}

interface Bytes {
  up: number;
  down: number;
}

const add = (to: Bytes, b: Bytes) => {
  to.up += b.up;
  to.down += b.down;
};
const busiest = (a: Bytes, b: Bytes) => b.up + b.down - (a.up + a.down);

/** The commands that the service answers. The rest is known to the window. */
const ASKS_SERVICE = new Set(["recent_query", "history_query", "traffic_query", "limits_list", "plan_status"]);

export function createPc(options: { now: number; scene?: Scene }) {
  const scene = options.scene ?? "busy";
  const began = options.now;
  /** Nothing is known from before Sluice was there, in unix seconds. */
  const installed = scene === "fresh" || scene === "not_installed" ? began / 1000 - 130 : -Infinity;
  let service: ServiceState = scene === "not_installed" ? "not_installed" : scene === "stopped" || scene === "cutoff_stopped" ? "stopped" : "running";
  let lockdown = scene === "cutoff" || scene === "cutoff_stopped";
  let prompt = true;
  let blockNew = false;
  const rules = new Map<string, Rule>();
  const since = new Map<string, Since[]>();
  const cutSince: { from: number; on: boolean }[] = [{ from: -Infinity, on: lockdown }];
  const profiles: Profile[] = [
    { name: "Home", apps: 2, network: "Willow Lane 5G" },
    { name: "Phone hotspot", apps: 5, network: null },
  ];
  const prefs: Prefs = {
    keep_in_tray: true,
    rate_unit: "bits",
    plan: { enabled: true, allowance_bytes: 500e9, reset_day: 1, reset_hour: 0 },
    notify_new_app: true,
    notify_upload: true,
    notify_system: true,
    notify_device: false,
    notify_weekly: true,
  };
  let autostart = true;
  let wifiOn = false;
  let pingOn = true;
  let muted: string[] = [];
  const named = (part: string) => PROGRAMS.find((p) => p.app.includes(part))!;

  const nowS = Math.floor(began / 1000);
  let alerts: Alert[] = ([
    [4, "unusual_upload", named("onedrive"), 420e6],
    [95, "new_app", named("sync-helper"), 0],
    [60 * 9, "dns_changed", null, 0],
    [60 * 26, "new_app", named("vlc"), 0],
    [60 * 30, "unusual_upload", named("dropbox"), 1.9e9],
    [60 * 52, "new_device", null, 0],
    [60 * 74, "hosts_changed", null, 2],
    [60 * 98, "new_app", named("acrobat"), 0],
    [60 * 99, "new_app", named("dropbox"), 0],
  ] as const).map(([minutes, kind, p, bytes], i) => ({
    id: 40 - i,
    at: nowS - minutes * 60,
    kind,
    app: p?.app ?? "",
    name: p?.name ?? (kind === "new_device" ? "Kitchen tablet" : kind === "dns_changed" ? "192.0.2.53" : ""),
    bytes,
    program: p?.app,
  }));
  if (scene === "fresh" || scene === "not_installed" || scene === "stopped" || scene === "mismatch") alerts = [];

  function note(app: string, from: number): void {
    const r = rules.get(app);
    const list = since.get(app) ?? since.set(app, [{ from: -Infinity, blocked: false, up: null }]).get(app)!;
    const idle = r ? waiting(r, from) : false;
    list.push({ from, blocked: !!r?.blocked && !idle, up: r && !idle ? r.up_bps : null });
  }

  function inHours(s: Schedule, at: number): boolean {
    const d = new Date(at);
    const minute = d.getHours() * 60 + d.getMinutes();
    const today = (d.getDay() + 6) % 7;
    const on = (day: number) => (s.days & (1 << ((day + 7) % 7))) !== 0;
    if (s.from < s.to) return on(today) && minute >= s.from && minute < s.to;
    return (on(today) && minute >= s.from) || (on(today - 1) && minute < s.to);
  }

  const waiting = (r: Rule, at: number) =>
    (r.schedule !== null && !inHours(r.schedule, at)) || (r.quota !== null && (r.used ?? 0) < r.quota.bytes);

  function rule(p: Program): Rule {
    const fresh: Rule = { app: p.app, name: p.name, blocked: false, up_bps: null, schedule: null, quota: null };
    return rules.get(p.app) ?? rules.set(p.app, fresh).get(p.app)!;
  }

  if (scene !== "fresh" && scene !== "not_installed") {
    rule(named("onedrive")).up_bps = 4 * MBPS;
    rule(named("photos")).blocked = true;
    const dropbox = rule(named("dropbox"));
    dropbox.up_bps = 1 * MBPS;
    // Always hours away from now, so that a waiting limit can be seen.
    const later = (new Date(began).getHours() + 5) % 24;
    dropbox.schedule = { from: later * 60, to: ((later + 7) % 24) * 60, days: 127 };
    const vlc = rule(named("vlc"));
    vlc.blocked = true;
    vlc.quota = { bytes: 20e9, period: "month" };
    vlc.used = 12.4e9;
    for (const app of rules.keys()) {
      note(app, began);
      const list = since.get(app)!;
      // In force since long before the window opened.
      list.push({ ...list[1], from: -Infinity });
      since.set(app, [list[2]]);
    }
  }

  /** Bytes per second at a time in unix milliseconds. */
  function rateAt(p: Program, ms: number): Bytes {
    if (ms >= began && (service !== "running" || cutSince.findLast((c) => c.from <= ms)?.on)) return { up: 0, down: 0 };
    const i = PROGRAMS.indexOf(p) * 7;
    const t = ms / 1000;
    let level =
      p.shape === "bulk"
        ? 0.1 + 0.95 * noise(i + 2, t / 23) ** 0.7
        : p.shape === "bursts"
          ? 0.2 + 1.5 * noise(i + 2, t / 7) ** 2.2
          : p.shape === "steady"
            ? 0.55 + 0.6 * noise(i + 2, t / 12)
            : Math.max(0, noise(i + 2, t / 19) - 0.55) * 2.6;
    if (scene === "quiet") level *= 0.004;
    const held = since.get(p.app)?.findLast((s) => s.from <= ms);
    if (held?.blocked) return { up: 0, down: 0 };
    const down = p.down * MBPS * level * (0.7 + 0.6 * noise(i, t / 2.6));
    const up = p.up * MBPS * (p.shape === "rare" ? level : level > 0 ? 0.6 + 0.7 * noise(i + 1, t / 4) : 0) * (scene === "quiet" ? 0.004 : 1);
    return { down: Math.round(down), up: Math.round(Math.min(up, held?.up ?? Infinity)) };
  }

  /** Bytes per second of each program while it is in use, from its last minutes. */
  const inUse = new Map(
    PROGRAMS.map((p) => {
      const sum = { up: 0, down: 0 };
      for (let k = 0; k < 90; k++) add(sum, rateAt(p, began - k * 6_700));
      return [p, { up: sum.up / 90, down: sum.down / 90 }];
    }),
  );

  /** How much of that it moved at a time further back. Somebody is at the PC in the morning, in the evening and now. */
  function usage(p: Program, t: number, offset: number): number {
    if (t < installed) return 0;
    const i = PROGRAMS.indexOf(p);
    const hour = ((t + offset) / HOUR) % 24;
    const ago = began / 1000 - LIVE_S - t;
    const between = (from: number, to: number) => Math.max(0, Math.min(1, (hour - from) * 3, (to - hour) * 3));
    const there = Math.max(between(7.8, 9.6), between(19.2, 22.4) * noise(48, t / DAY), Math.min(1, (1.8 * HOUR - ago) / 900));
    // Each program is in use for a few minutes at a time. The spell that is on now began a while ago.
    const spell = Math.max(0, Math.min(1, (noise(i + 60, t / 640) - 0.5) * 5));
    const on = Math.max(0, 1 - ago / 400);
    const busy = 0.012 * (hour < 6.5 ? 0.3 : 1) + 0.7 * Math.max(0, there) * spell;
    return on + (1 - on) * busy * (0.5 + noise(i + 30, t / 50));
  }

  /** Bytes in a minute, or in what has passed of it by `end`. */
  function bytesInMinute(p: Program, start: number, end: number, offset: number): Bytes {
    const sum = { up: 0, down: 0 };
    if (start + 60 <= began / 1000 - LIVE_S) {
      const [rate, share] = [inUse.get(p)!, usage(p, start + 30, offset) * 60];
      return { up: Math.round(rate.up * share), down: Math.round(rate.down * share) };
    }
    for (let t = start + 5; t < Math.min(start + 60, end); t += 10) {
      if (t < installed) continue;
      const r = rateAt(p, t * 1000);
      add(sum, { up: r.up * 10, down: r.down * 10 });
    }
    return sum;
  }

  const hours = new Map<string, Bytes>();

  function bytesInHour(p: Program, start: number, offset: number): Bytes {
    const key = `${p.app} ${start} ${offset}`;
    const known = hours.get(key);
    if (known) return known;
    const sum = { up: 0, down: 0 };
    for (let t = start; t < start + HOUR; t += 60) add(sum, bytesInMinute(p, t, start + HOUR, offset));
    hours.set(key, sum);
    return sum;
  }

  /** Bytes up to `end`, always added up from the same minutes, so a day is the sum of its hours. */
  function bytesIn(p: Program, start: number, end: number, offset: number): Bytes {
    const sum = { up: 0, down: 0 };
    if (start < began / 1000 - 32 * DAY) {
      // So long ago only days are known. A look at each of their hours is enough.
      const rate = inUse.get(p)!;
      for (let t = start + HOUR / 2; t < end; t += HOUR) {
        const share = usage(p, t, offset) * HOUR;
        add(sum, { up: Math.round(rate.up * share), down: Math.round(rate.down * share) });
      }
      return sum;
    }
    for (let t = start; t < end; ) {
      const whole = t % HOUR === 0 && t + HOUR <= end;
      add(sum, whole ? bytesInHour(p, t, offset) : bytesInMinute(p, t, end, offset));
      t += whole ? HOUR : 60;
    }
    return sum;
  }

  const bytesOfAll = (start: number, end: number, offset: number) => {
    const sum = { up: 0, down: 0 };
    for (const p of PROGRAMS) add(sum, bytesIn(p, start, end, offset));
    return sum;
  };
  const localOffset = (ms: number) => -new Date(ms).getTimezoneOffset() * 60;

  const totals = PROGRAMS.map((p) => bytesIn(p, Math.floor(began / 60_000) * 60 - 5 * HOUR, began / 1000, localOffset(began)));
  const peak = { down: { bps: 0, unix_ms: began }, up: { bps: 0, unix_ms: began } };
  for (let t = new Date(began).setHours(0, 0, 0, 0) / 1000; t < began / 1000; t += 60) {
    const all = bytesOfAll(t, t + 60, localOffset(began));
    for (const way of ["down", "up"] as const) {
      if (all[way] / 60 > peak[way].bps) peak[way] = { bps: Math.round(all[way] / 60), unix_ms: t * 1000 + 30_000 };
    }
  }

  /** The service measures once a second. The last time it did, as a timer that is a little early still means its own second. */
  const measured = (ms: number) => began + Math.floor((ms - began + 100) / 1000) * 1000;

  function snapshot(now: number): Snapshot {
    const ms = measured(now);
    const apps = PROGRAMS.map((p, i) => {
      const r = rateAt(p, ms);
      add(totals[i], r);
      return { app: p.app, name: p.name, pids: [p.pid], rate: { up_bps: r.up, down_bps: r.down }, total: { ...totals[i] } };
    }).filter((a, i) => a.rate.up_bps + a.rate.down_bps > 0 || rateAt(PROGRAMS[i], ms - 5000).down > 0);
    apps.sort((a, b) => b.rate.down_bps + b.rate.up_bps - (a.rate.down_bps + a.rate.up_bps));
    const down = apps.reduce((n, a) => n + a.rate.down_bps, 0);
    const up = apps.reduce((n, a) => n + a.rate.up_bps, 0);
    if (down > peak.down.bps) peak.down = { bps: down, unix_ms: ms };
    if (up > peak.up.bps) peak.up = { bps: up, unix_ms: ms };
    const open = connections(ms).rows.filter((c) => c.state !== "listening" && c.state !== "closed");
    return {
      unix_ms: ms,
      apps,
      peak_today: { down: { ...peak.down }, up: { ...peak.up } },
      session_total: totals.reduce((n, t) => ({ up: n.up + t.up, down: n.down + t.down }), { up: 0, down: 0 }),
      daemon: { mem_bytes: 22e6, cpu_pct: 0.3 },
      connections: { total: open.length, apps: new Set(open.map((c) => c.app)).size },
    };
  }

  function connections(ms: number): ConnectionsFrame {
    const rows: Connection[] = [];
    PROGRAMS.forEach((p, i) => {
      const r = rateAt(p, ms);
      const quiet = r.up + r.down === 0;
      p.flows.forEach((f, k) => {
        // A busy host has several connections open.
        const count = f.part > 0.4 && f.transport === "tcp" ? 3 : f.part > 0.1 ? 2 : 1;
        for (let n = 0; n < count; n++) {
          const closed = quiet || (n === 2 && Math.floor(ms / 9000) % 3 === 0);
          rows.push({
            app: p.app,
            name: p.name,
            pid: p.pid + n * 12,
            transport: f.transport,
            state: closed ? "closed" : f.transport === "udp" ? "open" : k === 3 && n === 0 ? "close_wait" : "established",
            local_port: 49_700 + i * 37 + k * 5 + n,
            remote_ip: f.ip,
            remote_port: f.port,
            host: f.host,
            scope: f.scope,
            rate: closed ? { up_bps: 0, down_bps: 0 } : { up_bps: Math.round((r.up * f.part) / count), down_bps: Math.round((r.down * f.part) / count) },
            first_seen_ms: began - (40 + i * 97 + k * 311 + n * 1700) * 1000,
            before_start: k === 0 && n === 0 && i % 4 === 1,
          });
        }
      });
      if (i % 3 === 0) {
        rows.push({
          app: p.app, name: p.name, pid: p.pid, transport: "tcp", state: "listening", local_port: 7680 + i, remote_ip: null, remote_port: null,
          host: null, scope: null, rate: { up_bps: 0, down_bps: 0 }, first_seen_ms: began - 9e6, before_start: true,
        });
      }
    });
    return { unix_ms: ms, rows, omitted: 0, untracked: 0 };
  }

  function recent(ms: number, rates: boolean): RecentReply {
    const last = Math.floor(ms / 5000) * 5;
    const buckets = [];
    for (let start = last - 355; start <= last; start += 5) {
      const sum = { up: 0, down: 0 };
      for (const p of PROGRAMS) for (let s = 0; s < 5; s++) add(sum, rateAt(p, (start + s) * 1000));
      buckets.push({ start, ...sum });
    }
    const at = Array.from({ length: LIVE_S }, (_, i) => measured(ms) - (LIVE_S - 1 - i) * 1000).filter((t) => t / 1000 >= installed);
    const apps = PROGRAMS.map((p) => {
      const r = at.map((t) => rateAt(p, t));
      return { app: p.app, name: p.name, up: r.map((b) => b.up), down: r.map((b) => b.down) };
    }).filter((a) => a.up.some((v) => v > 0) || a.down.some((v) => v > 0));
    const total = (a: { up: number[]; down: number[] }) => [...a.up, ...a.down].reduce((n, v) => n + v, 0);
    apps.sort((a, b) => total(b) - total(a));
    return { bucket_secs: 5, from: Math.max(installed, last - 3600), buckets, rates: rates ? { at, apps } : null };
  }

  function history(q: HistoryQuery, ms: number): HistoryReply {
    // Nothing is known of the time to come.
    const known = Math.min(q.end, ms / 1000);
    const first = Math.floor((q.start + q.utc_offset_secs) / q.bucket_secs) * q.bucket_secs - q.utc_offset_secs;
    const apps = PROGRAMS.map((p) => ({ app: p.app, name: p.name, up: 0, down: 0 }));
    const buckets = [];
    for (let start = first; start < q.end; start += q.bucket_secs) {
      const sum = { up: 0, down: 0 };
      const end = Math.min(start + q.bucket_secs, known);
      PROGRAMS.forEach((p, i) => {
        const b = bytesIn(p, start, end, q.utc_offset_secs);
        add(apps[i], b);
        if (q.app === null || q.app === p.app) add(sum, b);
      });
      buckets.push({ start, ...sum });
    }
    return { buckets, apps: apps.sort(busiest) };
  }

  function traffic(q: TrafficQuery): TrafficReply {
    const now = began / 1000;
    const up = (n: number, unit: number) => Math.ceil(n / unit) * unit;
    const bucket =
      q.bucket_secs >= DAY || q.start < now - 31 * DAY ? up(q.bucket_secs, DAY) : q.start < now - DAY - HOUR / 2 ? up(q.bucket_secs, HOUR) : q.bucket_secs;
    const shift = bucket >= DAY ? q.utc_offset_secs : 0;
    const unit = bucket >= DAY ? DAY : bucket >= HOUR ? HOUR : 60;
    const first = Math.floor((q.start + shift) / unit) * unit - shift;
    const count = Math.max(1, Math.ceil((q.end - first) / bucket));
    const f = q.filter;
    const passes = (p: Program, flow: Flow, skip: string) =>
      (skip === "app" || f.apps.length === 0 || f.apps.includes(p.app)) &&
      (skip === "host" || f.hosts.length === 0 || f.hosts.includes(flow.host ?? flow.ip)) &&
      (skip === "kind" || f.kinds.length === 0 || f.kinds.includes(flow.kind)) &&
      (skip === "scope" || f.scope === null || f.scope === flow.scope);
    const get = <K, V extends Bytes>(m: Map<K, V>, k: K, fresh: () => V) => m.get(k) ?? m.set(k, fresh()).get(k)!;
    const zero = () => ({ up: 0, down: 0 });
    const apps = new Map<Program, Bytes>();
    const hosts = new Map<string, Bytes & { by: Map<Program, Bytes>; flow: Flow }>();
    const kinds = new Map<string, Bytes>();
    const scopes = { internet: zero(), local: zero(), unclassified: zero() };
    const streams = PROGRAMS.map((p) => ({ app: p.app, name: p.name, up: new Array<number>(count).fill(0), down: new Array<number>(count).fill(0) }));
    const buckets = Array.from({ length: count }, (_, n) => ({ start: first + n * bucket, up: 0, down: 0 }));
    for (let n = 0; n < count; n++) {
      const { start } = buckets[n];
      PROGRAMS.forEach((p, i) => {
        const all = bytesIn(p, start, Math.min(start + bucket, q.end), q.utc_offset_secs);
        for (const flow of p.flows) {
          const b = { up: Math.round(all.up * flow.part), down: Math.round(all.down * flow.part) };
          if (passes(p, flow, "")) {
            add(buckets[n], b);
            streams[i].up[n] += b.up;
            streams[i].down[n] += b.down;
          }
          if (passes(p, flow, "app")) add(get(apps, p, zero), b);
          if (passes(p, flow, "host")) {
            const h = get(hosts, flow.host ?? flow.ip, () => ({ ...zero(), by: new Map(), flow }));
            add(h, b);
            add(get(h.by, p, zero), b);
          }
          if (passes(p, flow, "kind")) add(get(kinds, flow.kind, zero), b);
          if (passes(p, flow, "scope")) add(scopes[flow.scope], b);
        }
      });
    }
    const total = (s: { up: number[]; down: number[] }) => [...s.up, ...s.down].reduce((a, b) => a + b, 0);
    const own = streams.filter((s) => total(s) > 0).sort((a, b) => total(b) - total(a));
    const rest = own.splice(8);
    if (rest.length) {
      const sum = (pick: "up" | "down") => buckets.map((_, n) => rest.reduce((t, s) => t + s[pick][n], 0));
      own.push({ app: "", name: "Other", up: sum("up"), down: sum("down") });
    }
    return {
      bucket_secs: bucket,
      buckets,
      apps: [...apps].map(([p, b]) => ({ app: p.app, name: p.name, ...b })).sort(busiest),
      hosts: [...hosts]
        .map(([host, h]) => {
          const top = [...h.by].sort((a, b) => busiest(a[1], b[1]))[0][0];
          const ip = h.flow.host !== null && h.flow.scope === "internet" ? h.flow.ip : null;
          return { host, ip, scope: h.flow.scope, top_app: top.app, top_app_name: top.name, up: h.up, down: h.down };
        })
        .sort(busiest),
      kinds: [...kinds].map(([kind, b]) => ({ kind, ...b })).sort(busiest),
      scopes,
      streams: own,
    };
  }

  function limitsReply(ms: number): LimitsReply {
    return {
      rules: [...rules.values()].map((r) => {
        const idle = waiting(r, ms);
        return { ...r, active: r.blocked && !idle, cap_active: r.up_bps !== null && !idle, waiting: idle };
      }),
      profiles: profiles.map((p) => ({ ...p })),
      network: "Willow Lane 5G",
      block_new: blockNew,
      block_new_from: null,
      lockdown,
      lockdown_state: lockdown ? "on" : "off",
      prompt,
      problem: null,
      cap_problem: null,
    };
  }

  function change(c: LimitChange, ms: number): { result: "done" } {
    if (c.kind === "lockdown") {
      lockdown = c.on;
      cutSince.push({ from: ms, on: c.on });
    } else if (c.kind === "prompt") prompt = c.on;
    else if (c.kind === "block_new") blockNew = c.on;
    else if ("name" in c) {
      const at = profiles.findIndex((p) => p.name === c.name);
      if (c.kind === "profile_delete") profiles.splice(at, 1);
      else if (c.kind === "profile_save" && at < 0) profiles.push({ name: c.name, apps: rules.size, network: null });
      else if (c.kind === "profile_here") for (const p of profiles) p.network = p.name === c.name ? "Willow Lane 5G" : p.network === "Willow Lane 5G" ? null : p.network;
      else if (c.kind === "profile_away") profiles[at].network = null;
    } else {
      const p = PROGRAMS.find((x) => x.app === c.app);
      if (p) {
        const r = rule(p);
        const setQuota = (quota: Quota | null) => {
          r.quota = quota;
          r.used = quota ? 0.62 * quota.bytes : undefined;
        };
        if (c.kind === "set") {
          const { quota, ...rest } = c.limit;
          Object.assign(r, rest);
          setQuota(quota);
        }
        if (c.kind === "block") r.blocked = true;
        if (c.kind === "unblock") r.blocked = false;
        if (c.kind === "cap") r.up_bps = c.up_bps;
        if (c.kind === "uncap") r.up_bps = null;
        if (c.kind === "schedule") r.schedule = c.schedule;
        if (c.kind === "quota") setQuota(c.quota);
        if (!r.blocked && r.up_bps === null) rules.delete(p.app);
        note(p.app, ms);
      }
    }
    return { result: "done" };
  }

  function plan(ms: number): PlanStatus | null {
    if (!prefs.plan.enabled) return null;
    const d = new Date(ms);
    const start = new Date(d.getFullYear(), d.getMonth() - (d.getDate() < prefs.plan.reset_day ? 1 : 0), prefs.plan.reset_day, prefs.plan.reset_hour);
    const end = new Date(start.getFullYear(), start.getMonth() + 1, prefs.plan.reset_day, prefs.plan.reset_hour);
    const used = bytesOfAll(start.getTime() / 1000, ms / 1000, localOffset(ms));
    return { ...used, allowance: prefs.plan.allowance_bytes, start: start.getTime() / 1000, end: end.getTime() / 1000, runs_out: null };
  }

  function ping(ms: number) {
    const minute = Math.floor(ms / 60_000) * 60;
    const lost = (k: number) => (k === 22 || k === 23 ? 7 : k === 41 ? 1 : 0);
    return {
      on: pingOn,
      last: pingOn ? { at: Math.floor(ms / 1000), router_ms: 2, internet_ms: Math.round(11 + 6 * noise(5, ms / 7000)) } : null,
      unanswered: false,
      minutes: pingOn
        ? Array.from({ length: 60 }, (_, k) => {
            const got = 12 - lost(k);
            return { at: minute - (59 - k) * 60, sent: 12, lost: lost(k), sum_ms: Math.round(got * (10 + 14 * noise(8, k / 2.3) ** 2 + (k === 41 ? 40 : 0))) };
          })
        : [],
      dropouts: pingOn ? [{ from: minute - 37 * 60, to: minute - 36 * 60 + 12, side: "beyond" as const }] : [],
    };
  }

  function status(): DaemonStatus {
    if (service !== "running") return { state: "not_running" };
    if (scene === "mismatch") return { state: "version_mismatch", daemon_version: "0.15.0", daemon_protocol: 17, client_version: "0.16.0", client_protocol: 18 };
    return { state: "connected" };
  }

  /** The backend's answer to a command, `NO_ANSWER` if there is no such command. Throws when the service would refuse. */
  function answer(command: string, args: Record<string, any>, ms: number): unknown {
    if (ASKS_SERVICE.has(command) && status().state !== "connected") throw "not running";
    switch (command) {
      case "daemon_status": return status();
      case "service_state": return service;
      case "run_service_action":
        service = args.action === "stop" ? "stopped" : /^uninstall/.test(args.action) ? "not_installed" : "running";
        return { result: "done" };
      case "recent_query":
        if (scene === "no_history") throw "history unavailable";
        return recent(ms, args.rates === true);
      case "history_query": return history(args.query, ms);
      case "traffic_query":
        if (scene === "no_history") throw "history unavailable";
        return traffic(args.query);
      case "limits_list": return limitsReply(ms);
      case "limits_change": return change(args.change, ms);
      // The made-up PC runs Windows, which marks networks itself.
      case "own_network_set": return null;
      case "lockdown_state": return lockdown ? "on" : "off";
      case "alerts_list": return alerts.map((a) => ({ ...a }));
      case "alerts_muted": return muted;
      case "alert_ignore":
        alerts = alerts.filter((a) => a.id !== args.id);
        return null;
      case "alerts_clear":
        alerts = alerts.filter((a) => a.id > args.shown);
        return null;
      case "alert_mute":
        muted = [...new Set([...muted, args.app])];
        alerts = alerts.filter((a) => a.kind !== "unusual_upload" || a.app !== args.app);
        return null;
      case "alert_unmute":
        muted = muted.filter((m) => m !== args.program);
        return null;
      case "app_signature": {
        const by = PROGRAMS.find((p) => p.app === args.app)?.signer ?? null;
        return { by, note: by === null ? "It is not signed by a publisher." : null };
      }
      case "plan_status": return plan(ms);
      case "prefs_get": return structuredClone(prefs);
      case "prefs_set_plan":
        if (args.plan) prefs.plan = args.plan;
        return structuredClone(prefs);
      case "prefs_set_rate_unit":
        prefs.rate_unit = args.unit;
        return null;
      case "prefs_set_keep_in_tray":
        prefs.keep_in_tray = args.on;
        return structuredClone(prefs);
      case "prefs_set_notify":
        Object.assign(prefs, { notify_new_app: args.newApp, notify_upload: args.upload, notify_system: args.system, notify_device: args.device, notify_weekly: args.weekly });
        return null;
      case "autostart_state": return autostart;
      case "tray_is_there": return true;
      case "autostart_set": return (autostart = args.on);
      case "ping_status": return ping(ms);
      case "ping_set":
        pingOn = args.on;
        return null;
      case "ping_host": return args.ip.startsWith("192.0.2.") ? null : args.ip.startsWith("192.168.") ? 3 : 14 + (args.ip.length % 5) * 7;
      case "wifi_status": return { on: wifiOn, access: wifiOn ? "read" : "unknown", warned: [] };
      case "wifi_set":
        wifiOn = args.on;
        return null;
      case "wifi_check":
      case "wifi_trust":
      case "open_location_settings": return null;
      case "service_names": return { 1884: ["Windows Update", "Background Intelligent Transfer Service"], 1896: ["Delivery Optimization"], 1908: ["DNS Client"] };
      case "claim_open_check": return { first: false, offer: scene === "update" ? "0.17.0" : null };
      case "open_check_done":
      case "open_release_page":
      case "open_support_page":
      case "open_main_window":
      case "show_main_window":
      case "close_popup":
      case "connections_start":
      case "connections_stop":
      case "app_icon":
      case "save_export":
      case "window_tint":
      case "prefs_set_tray_look": return null;
      case "list_fetch": return args.name === "countries" ? countryFiles() : null;
      case "home_country": return "GB";
      case "fonts_list": return ["Aptos", "Arial", "Bahnschrift", "Calibri", "Cambria", "Candara", "Comic Sans MS", "Consolas", "Constantia", "Corbel", "Georgia", "Ink Free", "Segoe Print", "Segoe UI", "Sitka Text", "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana"];
      case "plugin:app|version": return "0.16.0";
      default: return NO_ANSWER;
    }
  }

  return { answer, snapshot, connections, status };
}
