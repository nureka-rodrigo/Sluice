// Names of programs as people would say them. No Solid, DOM or Tauri imports, so Node can run the tests.
import { PLATFORM } from "./platform.ts";

export function plainName(app: string, name: string): string {
  if (app === "") return "Other apps";
  if (app.toLowerCase() === "system") return PLATFORM.systemApp;
  if (app === "unknown") return "Unknown program";
  // Every shared Windows service runs in one of these, and Sluice cannot tell them apart by app.
  return /\\svchost\.exe$/i.test(app) ? "Windows services" : name;
}
