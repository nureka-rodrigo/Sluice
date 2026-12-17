import type { Peak, Snapshot } from "./types";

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
  };
}
