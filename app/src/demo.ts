import type { ConnState, Connection, ConnectionsFrame, HistoryQuery, HistoryReply, Peak, Snapshot } from "./types";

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
