import type { Snapshot } from "./types";

// Placeholder data until the GUI talks to sluiced over IPC.
const APPS = [
  { app: "C:\\Program Files (x86)\\Steam\\steam.exe", name: "Steam", up: 20e3, down: 4e6 },
  { app: "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", name: "Chrome", up: 40e3, down: 600e3 },
  { app: "C:\\Riot Games\\VALORANT\\live\\VALORANT.exe", name: "VALORANT", up: 15e3, down: 30e3 },
  { app: "C:\\Windows\\System32\\svchost.exe", name: "Windows Update", up: 2e3, down: 1.5e6 },
  { app: "C:\\Users\\me\\AppData\\Local\\Discord\\app\\Discord.exe", name: "Discord", up: 60e3, down: 90e3 },
];

const today = APPS.map(() => ({ up: 0, down: 0 }));

export function demoSnapshot(): Snapshot {
  const apps = APPS.map((a, i) => {
    const jitter = () => 0.6 + Math.random() * 0.8;
    const up = Math.round(a.up * jitter());
    const down = Math.round(a.down * jitter());
    today[i] = { up: today[i].up + up, down: today[i].down + down };
    return { app: a.app, name: a.name, pids: [1000 + i], rate: { up_bps: up, down_bps: down }, today: today[i] };
  });
  apps.sort((x, y) => y.rate.down_bps + y.rate.up_bps - (x.rate.down_bps + x.rate.up_bps));
  return { unix_ms: Date.now(), apps };
}
