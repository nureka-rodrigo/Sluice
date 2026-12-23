import type { Alert,
  ConnState,
  Connection,
  ConnectionsFrame,
  HistoryQuery,
  HistoryReply,
  Peak,
  RecentReply,
  Snapshot,
  TrafficQuery,
  TrafficReply,
} from "./types";

// Placeholder data until the GUI talks to sluiced over IPC.
const APPS = [
  { app: "C:\\Program Files (x86)\\Steam\\steam.exe", name: "Steam", up: 20e3, down: 4e6 },
  { app: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", name: "Chrome", up: 40e3, down: 600e3 },
  { app: "C:\\Riot Games\\VALORANT\\live\\VALORANT.exe", name: "VALORANT", up: 15e3, down: 30e3 },
  { app: "C:\\Windows\\System32\\svchost.exe", name: "Windows Update", up: 2e3, down: 1.5e6 },
  { app: "C:\\Users\\me\\AppData\\Local\\Discord\\app\\Discord.exe", name: "Discord", up: 60e3, down: 90e3 },
];

const total = APPS.map(() => ({ up: 0, down: 0 }));
const peak = { down: { bps: 0, unix_ms: 0 } as Peak, up: { bps: 0, unix_ms: 0 } as Peak };

export function demoSnapshot(): Snapshot {
  const apps = APPS.map((a, i) => {
    const jitter = () => 0.6 + Math.random() * 0.8;
    const up = Math.round(a.up * jitter());
    const down = Math.round(a.down * jitter());
    total[i] = { up: total[i].up + up, down: total[i].down + down };
    return { app: a.app, name: a.name, pids: [1000 + i], rate: { up_bps: up, down_bps: down }, total: total[i] };
  });
  apps.sort((x, y) => y.rate.down_bps + y.rate.up_bps - (x.rate.down_bps + x.rate.up_bps));
  const now = Date.now();
  const sum = (pick: (a: (typeof apps)[number]) => number) => apps.reduce((n, a) => n + pick(a), 0);
  const down = sum((a) => a.rate.down_bps);
  const up = sum((a) => a.rate.up_bps);
  if (down > peak.down.bps) peak.down = { bps: down, unix_ms: now };
  if (up > peak.up.bps) peak.up = { bps: up, unix_ms: now };
  return {
    unix_ms: now,
    apps,
    peak_today: { down: { ...peak.down }, up: { ...peak.up } },
    session_total: {
      up: total.reduce((n, t) => n + t.up, 0),
      down: total.reduce((n, t) => n + t.down, 0),
    },
    daemon: { mem_bytes: 24e6, cpu_pct: 0.4 },
    connections: demoCounts(now),
  };
}

const STEAM = 0;
const CHROME = 1;
const VALORANT = 2;
const UPDATE = 3;
const DISCORD = 4;

type Row = {
  app: number;
  transport: "tcp" | "udp";
  state: ConnState;
  local: number;
  ip: string | null;
  port: number | null;
  host: string | null;
  /** Bytes per second before jitter. */
  down: number;
  up: number;
  /** Seconds open when the demo started. */
  age: number;
  early?: boolean;
};

// Plausible connections for the browser demo: mixed apps, scopes and states,
// with some listeners and closed rows. Addresses are from the documentation
// ranges (RFC 5737) and private ranges.
const ROWS: Row[] = [
  { app: STEAM, transport: "tcp", state: "established", local: 50412, ip: "203.0.113.40", port: 443, host: "cdn.steamcontent.com", down: 3.2e6, up: 9e3, age: 190 },
  { app: STEAM, transport: "tcp", state: "established", local: 50413, ip: "203.0.113.41", port: 443, host: "cache2-syd1.steamcontent.com", down: 700e3, up: 3e3, age: 185 },
  { app: STEAM, transport: "tcp", state: "established", local: 50120, ip: "198.51.100.17", port: 27020, host: "api.steampowered.com", down: 4e3, up: 2e3, age: 5400, early: true },
  { app: STEAM, transport: "udp", state: "open", local: 27036, ip: "192.168.1.24", port: 27036, host: null, down: 1e3, up: 1e3, age: 3000 },
  { app: STEAM, transport: "udp", state: "listening", local: 27036, ip: null, port: null, host: null, down: 0, up: 0, age: 7200, early: true },
  { app: CHROME, transport: "tcp", state: "established", local: 51002, ip: "198.51.100.5", port: 443, host: "safebrowsing.googleapis.com", down: 4e3, up: 1e3, age: 12 },
  { app: CHROME, transport: "tcp", state: "established", local: 51010, ip: "198.51.100.88", port: 443, host: "www.youtube.com", down: 480e3, up: 12e3, age: 640 },
  { app: CHROME, transport: "udp", state: "open", local: 51044, ip: "198.51.100.88", port: 443, host: "www.youtube.com", down: 90e3, up: 8e3, age: 600 },
  { app: CHROME, transport: "tcp", state: "established", local: 51031, ip: "203.0.113.200", port: 443, host: null, down: 6e3, up: 2e3, age: 130 },
  { app: CHROME, transport: "tcp", state: "close_wait", local: 51022, ip: "203.0.113.9", port: 443, host: "fonts.gstatic.com", down: 0, up: 0, age: 95 },
  { app: CHROME, transport: "tcp", state: "closed", local: 51005, ip: "198.51.100.61", port: 443, host: "static.xx.fbcdn.net", down: 0, up: 0, age: 40 },
  { app: VALORANT, transport: "udp", state: "open", local: 54210, ip: "192.0.2.7", port: 7091, host: null, down: 28e3, up: 14e3, age: 1260 },
  { app: VALORANT, transport: "tcp", state: "established", local: 54230, ip: "192.0.2.80", port: 443, host: "valorant.dyn.riotcdn.net", down: 1.5e3, up: 700, age: 1300 },
  { app: VALORANT, transport: "tcp", state: "established", local: 54231, ip: "192.0.2.81", port: 5223, host: "chat.na2.lol.riotgames.com", down: 800, up: 400, age: 1290 },
  { app: UPDATE, transport: "tcp", state: "established", local: 52200, ip: "198.51.100.150", port: 443, host: "dl.delivery.mp.microsoft.com", down: 1.4e6, up: 2e3, age: 75 },
  { app: UPDATE, transport: "tcp", state: "syn_sent", local: 52210, ip: "198.51.100.151", port: 80, host: null, down: 0, up: 0, age: 1 },
  { app: UPDATE, transport: "tcp", state: "listening", local: 7680, ip: null, port: null, host: null, down: 0, up: 0, age: 86400, early: true },
  { app: DISCORD, transport: "tcp", state: "established", local: 53100, ip: "162.159.135.232", port: 443, host: "gateway.discord.gg", down: 5e3, up: 3e3, age: 14400, early: true },
  { app: DISCORD, transport: "udp", state: "open", local: 50000, ip: "203.0.113.77", port: 50004, host: "c-syd-4821.discord.media", down: 11e3, up: 7e3, age: 1500 },
  { app: DISCORD, transport: "udp", state: "listening", local: 50000, ip: null, port: null, host: null, down: 0, up: 0, age: 14400, early: true },
  { app: DISCORD, transport: "tcp", state: "established", local: 53120, ip: "192.168.1.2", port: 8009, host: "living-room-tv.local", down: 600, up: 300, age: 900 },
  { app: DISCORD, transport: "tcp", state: "closed", local: 53090, ip: "162.159.136.232", port: 443, host: "cdn.discordapp.com", down: 0, up: 0, age: 220 },
  { app: CHROME, transport: "udp", state: "open", local: 5353, ip: "224.0.0.251", port: 5353, host: null, down: 300, up: 100, age: 4000 },
  { app: UPDATE, transport: "tcp", state: "established", local: 52150, ip: "100.64.12.3", port: 22, host: null, down: 2e3, up: 1e3, age: 3700 },
  { app: STEAM, transport: "tcp", state: "last_ack", local: 50300, ip: "203.0.113.42", port: 443, host: "cdn.steamcontent.com", down: 0, up: 0, age: 410 },
];

const T0 = Date.now();

function scopeOf(ip: string | null): Connection["scope"] {
  if (ip === null) return null;
  return /^(10\.|192\.168\.|100\.64\.|224\.)/.test(ip) ? "local" : "internet";
}

/** One frame of made-up connections, in no particular order. */
export function demoConnections(now = Date.now()): ConnectionsFrame {
  const rows: Connection[] = ROWS.map((r) => {
    const jitter = () => 0.6 + Math.random() * 0.8;
    return {
      app: APPS[r.app].app,
      name: APPS[r.app].name,
      pid: 1000 + r.app,
      transport: r.transport,
      state: r.state,
      local_port: r.local,
      remote_ip: r.ip,
      remote_port: r.port,
      host: r.host,
      scope: scopeOf(r.ip),
      rate: { up_bps: Math.round(r.up * jitter()), down_bps: Math.round(r.down * jitter()) },
      first_seen_ms: Math.min(now, T0 - r.age * 1000),
      before_start: r.early === true,
    };
  });
  return { unix_ms: now, rows, omitted: 0, untracked: 0 };
}

function demoCounts(now: number) {
  const open = demoConnections(now).rows.filter((c) => c.state !== "listening" && c.state !== "closed");
  return { total: open.length, apps: new Set(open.map((c) => c.app)).size };
}

/**
 * Bytes an app moved in the bucket starting at `start`: quiet at night, busy
 * in the evening, with a ripple that never repeats exactly. Nothing is random,
 * so a refresh does not make the chart jump.
 */
function demoBytes(app: (typeof APPS)[number], i: number, start: number, bucket: number, offset: number) {
  const hour = ((start + offset) / 3600) % 24;
  const rhythm = 0.25 + 0.75 * Math.max(0, Math.sin(((hour - 6) / 24) * Math.PI * 2 - 0.5)) ** 2;
  const ripple = 0.7 + 0.3 * Math.sin(start / 977);
  const k = Math.max(0.05, Math.sin(start / 3600 + i) ** 2) * rhythm * ripple;
  const bytes = ((app.down + app.up) / 20) * k * bucket;
  return { down: Math.round(bytes * 0.9), up: Math.round(bytes * 0.1) };
}

/** Made-up history for a plain browser, shaped like the service's answer. */
export function demoHistory(q: HistoryQuery): HistoryReply {
  const bucket = q.bucket_secs;
  const first = Math.floor(q.start / bucket) * bucket;
  const count = Math.max(1, Math.ceil((q.end - first) / bucket));
  const buckets = [];
  const apps = APPS.map((a) => ({ app: a.app, name: a.name, up: 0, down: 0 }));
  for (let n = 0; n < count; n++) {
    const start = first + n * bucket;
    let up = 0;
    let down = 0;
    APPS.forEach((a, i) => {
      const b = demoBytes(a, i, start, bucket, q.utc_offset_secs);
      apps[i].up += b.up;
      apps[i].down += b.down;
      if (q.app === null || q.app === a.app) {
        up += b.up;
        down += b.down;
      }
    });
    buckets.push({ start, up, down });
  }
  apps.sort((x, y) => y.up + y.down - (x.up + x.down));
  return { buckets, apps };
}

/** Made-up last six minutes in five-second buckets, shaped like the service's answer. */
export function demoRecent(): RecentReply {
  const bucket = 5;
  const last = Math.floor(Date.now() / 1000 / bucket) * bucket;
  const buckets = [];
  for (let start = last - 360 + bucket; start <= last; start += bucket) {
    let up = 0;
    let down = 0;
    APPS.forEach((a, i) => {
      const b = demoBytes(a, i, start, bucket, 0);
      up += b.up;
      down += b.down;
    });
    // Short-lived bursts, so the fine graph looks like traffic and not a line.
    const burst = 0.6 + 0.4 * Math.sin(start / 7) * Math.sin(start / 23) + 0.5 * Math.max(0, Math.sin(start / 41)) ** 4;
    buckets.push({ start, up: Math.round(up * burst), down: Math.round(down * burst) });
  }
  return { bucket_secs: bucket, from: last - 360, buckets, rates: null };
}

/** Where each demo app sends its bytes: a host, a traffic type, a side of the router, and a share of the app's traffic. */
const DEMO_FLOWS = [
  { app: STEAM, host: "cdn.steamstatic.com", kind: "HTTPS", scope: "internet", weight: 0.8 },
  { app: STEAM, host: "192.168.1.20", kind: "SMB", scope: "local", weight: 0.1 },
  { app: STEAM, host: "cm.steampowered.com", kind: "QUIC", scope: "internet", weight: 0.1 },
  { app: CHROME, host: "www.youtube.com", kind: "QUIC", scope: "internet", weight: 0.55 },
  { app: CHROME, host: "fonts.gstatic.com", kind: "HTTPS", scope: "internet", weight: 0.25 },
  { app: CHROME, host: "dns.google", kind: "DNS", scope: "internet", weight: 0.05 },
  { app: CHROME, host: "192.168.1.1", kind: "HTTP", scope: "local", weight: 0.15 },
  { app: VALORANT, host: "192.0.2.7", kind: "Other", scope: "internet", weight: 1 },
  { app: UPDATE, host: "download.windowsupdate.com", kind: "HTTP", scope: "internet", weight: 0.9 },
  { app: UPDATE, host: "239.255.255.250", kind: "SSDP", scope: "local", weight: 0.1 },
  { app: DISCORD, host: "gateway.discord.gg", kind: "HTTPS", scope: "internet", weight: 0.7 },
  { app: DISCORD, host: "discord-media.example.net", kind: "QUIC", scope: "internet", weight: 0.3 },
] as const;

/**
 * Made-up traffic for a plain browser, shaped like the service's answer:
 * windows older than a day come back in hour buckets and old ones in days,
 * and each list leaves out its own dimension's filter.
 */
export function demoTraffic(q: TrafficQuery): TrafficReply {
  const nowS = Date.now() / 1000;
  const HOUR = 3600;
  const DAY = 86400;
  const up = (n: number, unit: number) => Math.ceil(n / unit) * unit;
  const bucket =
    q.bucket_secs >= DAY || q.start < nowS - 31 * DAY
      ? up(q.bucket_secs, DAY)
      : q.start < nowS - DAY
        ? up(q.bucket_secs, HOUR)
        : q.bucket_secs;
  const first = Math.floor(q.start / bucket) * bucket;
  const count = Math.max(1, Math.ceil((q.end - first) / bucket));
  const f = q.filter;
  const passes = (flow: (typeof DEMO_FLOWS)[number], skip: "app" | "host" | "kind" | "scope" | "none") =>
    (skip === "app" || f.apps.length === 0 || f.apps.includes(APPS[flow.app].app)) &&
    (skip === "host" || f.hosts.length === 0 || f.hosts.includes(flow.host)) &&
    (skip === "kind" || f.kinds.length === 0 || f.kinds.includes(flow.kind)) &&
    (skip === "scope" || f.scope === null || f.scope === flow.scope);

  const buckets = [];
  const apps = new Map<number, { up: number; down: number }>();
  const hosts = new Map<string, { app: number; up: number; down: number; top: number }>();
  const kinds = new Map<string, { up: number; down: number }>();
  const scopes = { internet: { up: 0, down: 0 }, local: { up: 0, down: 0 }, unclassified: { up: 0, down: 0 } };
  const add = (m: { up: number; down: number }, b: { up: number; down: number }) => {
    m.up += b.up;
    m.down += b.down;
  };

  for (let n = 0; n < count; n++) {
    const start = first + n * bucket;
    const sum = { up: 0, down: 0 };
    for (const flow of DEMO_FLOWS) {
      const base = demoBytes(APPS[flow.app], flow.app, start, bucket, q.utc_offset_secs);
      const b = { up: Math.round(base.up * flow.weight), down: Math.round(base.down * flow.weight) };
      if (passes(flow, "none")) add(sum, b);
      if (passes(flow, "app")) add(apps.get(flow.app) ?? apps.set(flow.app, { up: 0, down: 0 }).get(flow.app)!, b);
      if (passes(flow, "host")) {
        const h = hosts.get(flow.host) ?? hosts.set(flow.host, { app: flow.app, up: 0, down: 0, top: -1 }).get(flow.host)!;
        add(h, b);
        // The busiest app of a host: the one with the most bytes here.
        if (b.up + b.down > h.top) {
          h.top = b.up + b.down;
          h.app = flow.app;
        }
      }
      if (passes(flow, "kind")) add(kinds.get(flow.kind) ?? kinds.set(flow.kind, { up: 0, down: 0 }).get(flow.kind)!, b);
      if (passes(flow, "scope")) add(scopes[flow.scope], b);
    }
    buckets.push({ start, up: sum.up, down: sum.down });
  }

  const byBytes = <T extends { up: number; down: number }>(a: T, b: T) => b.up + b.down - (a.up + a.down);
  return {
    bucket_secs: bucket,
    buckets,
    apps: [...apps].map(([i, t]) => ({ app: APPS[i].app, name: APPS[i].name, ...t })).sort(byBytes),
    hosts: [...hosts]
      .map(([host, t]) => ({ host, top_app: APPS[t.app].app, top_app_name: APPS[t.app].name, up: t.up, down: t.down }))
      .sort(byBytes),
    kinds: [...kinds].map(([kind, t]) => ({ kind, ...t })).sort(byBytes),
    scopes,
    streams: [],
  };
}

/** Made-up alerts for a plain browser. */
export function demoAlerts(now = Date.now()): Alert[] {
  const ago = (minutes: number) => Math.floor(now / 1000) - minutes * 60;
  return [
    { id: 3, at: ago(4), kind: "unusual_upload", app: "c:\\program files\\onedrive\\onedrive.exe", name: "OneDrive", bytes: 420e6 },
    { id: 2, at: ago(95), kind: "new_app", app: "c:\\users\\demo\\appdata\\sync-helper.exe", name: "sync-helper", bytes: 0 },
    { id: 1, at: ago(1700), kind: "new_app", app: "c:\\games\\launcher.exe", name: "Game Launcher", bytes: 0 },
  ];
}
