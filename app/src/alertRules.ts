import { invoke } from "@tauri-apps/api/core";
import { createResource } from "solid-js";
import { limitOf } from "./limits";
import { limits } from "./limitsStore";
import type { Alert, LimitStatus } from "./types";

/**
 * The limit on the app of an alert. An update moves a program, and its limit with it, so it is looked
 * for by the program as well as by the path.
 */
export function createAlertRules(): (a: Alert) => LimitStatus | undefined {
  const [keys] = createResource(
    () => limits()?.rules.map((r) => r.app).join("\n") || undefined,
    async (joined) => {
      const apps = joined.split("\n");
      const found = await invoke<string[]>("program_keys", { apps }).catch(() => []);
      return new Map(found.map((key, i) => [key, apps[i]]));
    },
  );
  return (a) => limitOf(limits(), a.app) ?? limitOf(limits(), keys.latest?.get(a.program ?? "") ?? "");
}
