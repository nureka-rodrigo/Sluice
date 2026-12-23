// Development only: a made-up PC in place of Sluice's backend, when the page is open in a plain
// browser. The dev server loads this ahead of the app (see vite.config.ts), so the app itself runs
// the same code as in its own window. A build holds none of it.
//
// In the address: ?demo=quiet, fresh, not_installed, stopped, mismatch, cutoff, cutoff_stopped,
// update or no_history picks a state to look at, &refuse says no to every admin prompt, &popup opens
// the tray popup, and &look=theme:dusk,mode:dark,size:125 starts with that look.
import { emit } from "@tauri-apps/api/event";
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { DaemonStatus } from "../types";
import { setKnowsGates } from "../gateHint";
import { LOOK_KEY } from "../look/look";
import { saveAutoCheck } from "../update";
import { createPc, NO_ANSWER, type Scene } from "./pc";
import { PROGRAMS } from "./programs";

/** How long the admin prompt and the work after it take. */
const CHANGE_MS = 900;

/** A stand-in for the program's own icon: its first letter on its colour. */
function icon(app: string): string | null {
  const program = PROGRAMS.find((p) => p.app === app);
  if (!program) return null;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const c = canvas.getContext("2d")!;
  c.fillStyle = program.tint;
  c.beginPath();
  c.roundRect(4, 4, 56, 56, 14);
  c.fill();
  c.fillStyle = "#fff";
  c.font = "600 36px 'Segoe UI', sans-serif";
  c.textAlign = "center";
  c.textBaseline = "middle";
  c.fillText(program.name.replace(/^(Microsoft|Google|Adobe|Host Process for) /, "")[0].toUpperCase(), 32, 34);
  return canvas.toDataURL("image/png");
}

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

function start(): void {
  const wanted = new URLSearchParams(location.search);
  const scene = (wanted.get("demo") ?? "busy") as Scene;
  const pc = createPc({ now: Date.now(), scene });
  let connections = false;
  // Only a PC that is new to Sluice has to be told what the gates are for.
  setKnowsGates(scene !== "fresh" && scene !== "not_installed");
  // The offer only comes to those who asked Sluice to look for it.
  if (scene === "update") saveAutoCheck(localStorage, true);

  const look = wanted.get("look");
  if (look) {
    const parts = look.split(",").map((part) => part.split(":"));
    localStorage.setItem(LOOK_KEY, JSON.stringify(Object.fromEntries(parts.map(([key, v]) => [key, /^\d+$/.test(v) ? Number(v) : v]))));
  }

  mockWindows(wanted.has("popup") ? "popup" : "main");
  mockIPC(
    async (command, payload) => {
      const args = (payload ?? {}) as Record<string, any>;
      if (command === "app_icon") return icon(args.path);
      if (command === "save_export") return `C:\\Users\\Sam\\Downloads\\${args.name}`;
      if (command === "connections_start" || command === "connections_stop") {
        connections = command === "connections_start";
        if (connections) void emit("connections", pc.connections(Date.now()));
        return null;
      }
      if (command === "limits_change" || command === "run_service_action") {
        await wait(CHANGE_MS);
        if (wanted.has("refuse")) return { result: "cancelled" };
      }
      const answer = pc.answer(command, args, Date.now());
      if (answer === NO_ANSWER) throw new Error(`the made-up PC has no answer to ${command}`);
      return answer;
    },
    { shouldMockEvents: true },
  );

  let told: DaemonStatus["state"] | null = null;
  setInterval(() => {
    const status = pc.status();
    if (status.state !== told) void emit("daemon-status", status);
    told = status.state;
    if (status.state !== "connected") return;
    const now = Date.now();
    void emit("snapshot", pc.snapshot(now));
    if (connections) void emit("connections", pc.connections(now));
  }, 1000);
}

if (!("__TAURI_INTERNALS__" in window)) start();
