// Alerts as rows with what can be done about each.
import { invoke } from "@tauri-apps/api/core";
import { createResource, createSignal, For, Show } from "solid-js";
import { alertText, alertTitle, alertWhen } from "./alerts";
import { ignoreAlert, muteApp } from "./alertsStore";
import { UpIcon, WarningIcon } from "./icons";
import { limitable, limitOf } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import type { Alert, Publisher } from "./types";

// Counts the times the window came to the front.
const [looks, setLooks] = createSignal(0);
if (typeof window !== "undefined") window.addEventListener("focus", () => setLooks((n) => n + 1));

export default function AlertList(props: { alerts: Alert[]; beforeBlock?: () => void }) {
  // An update moves a program, and its limit with it, so a limit is matched
  // by the program as well as by the path.
  const [keys] = createResource(
    () => limits()?.rules.map((r) => r.app).join("\n") || undefined,
    async (joined) => {
      const apps = joined.split("\n");
      const found = await invoke<string[]>("program_keys", { apps }).catch(() => []);
      return new Map(found.map((key, i) => [key, apps[i]]));
    },
  );
  const ruleOf = (a: Alert) =>
    limitOf(limits(), a.app) ?? limitOf(limits(), keys.latest?.get(a.program ?? "") ?? "");

  /** Do what takes the row away, then keep the focus in the list. */
  const dismiss = async (e: MouseEvent, action: () => Promise<void>) => {
    const row = (e.currentTarget as HTMLElement).closest("li")!;
    const list = row.parentElement!;
    const index = [...list.children].indexOf(row);
    await action();
    const next = list.children[Math.min(index, list.children.length - 1)];
    next?.querySelector<HTMLButtonElement>("button:last-of-type")?.focus();
  };

  const block = (a: Alert) => {
    // A dialog would be in the way of the admin prompt and of what is said after.
    props.beforeBlock?.();
    void changeLimit({ kind: "block", app: a.app }, a.name);
  };

  const unblock = (a: Alert) => {
    const app = ruleOf(a)?.app ?? a.app;
    props.beforeBlock?.();
    void changeLimit({ kind: "unblock", app }, a.name);
  };

  return (
    <ul class="alerts">
      <For each={props.alerts}>
        {(a) => {
          // Only a new program's file is worth a look: the rest are known.
          const [signature] = createResource(
            // Asked again when the window comes back: a file caught half written may be done.
            () => (a.kind === "new_app" ? [a.app, looks()] : false),
            ([app]) => invoke<Publisher>("app_signature", { app }).then((p) => p.note).catch(() => null),
          );
          return (
          <li class="alert">
            <span class={`chip-icon chip-icon--${a.kind === "unusual_upload" ? "up" : "primary"}`} aria-hidden="true">
              <Show when={a.kind !== "unusual_upload"} fallback={<UpIcon size={24} />}>
                <WarningIcon size={24} />
              </Show>
            </span>
            <div class="alert__text">
              <span>
                <span class="alert__title">{alertTitle(a)}</span>
                <span class="alert__when">{alertWhen(a.at)}</span>
              </span>
              <span class="alert__what" title={a.app || a.name}>{alertText(a, ruleOf(a)?.for_new === true && ruleOf(a)?.active === true)}</span>
              <Show when={signature()}>
                <span class="alert__what alert__warn">{signature()}</span>
              </Show>
            </div>
            <div class="alert__actions">
              <Show when={a.kind === "unusual_upload"}>
                <button
                  type="button"
                  class="text-btn"
                  aria-label={`Don't warn about this app: ${a.name}`}
                  onClick={(e) => void dismiss(e, () => muteApp(a.app))}
                >
                  Don't warn about this app
                </button>
              </Show>
              <Show when={limitable(a.app)}>
                <Show
                  when={ruleOf(a)?.blocked}
                  fallback={
                    <button
                      type="button"
                      class="text-btn"
                      aria-label={`Block ${a.name}`}
                      disabled={limits() === null || pending() !== null}
                      onClick={() => block(a)}
                    >
                      Block
                    </button>
                  }
                >
                  <span class="alert__done">{ruleOf(a)?.active ? "Blocked" : ruleOf(a)?.waiting ? "Block waiting" : "Block not in effect"}</span>
                  <button
                    type="button"
                    class="text-btn"
                    aria-label={`Unblock ${a.name}`}
                    disabled={limits() === null || pending() !== null}
                    onClick={() => unblock(a)}
                  >
                    Unblock
                  </button>
                </Show>
              </Show>
              <button
                type="button"
                class="text-btn"
                aria-label={`Ignore: ${a.name || alertTitle(a)}`}
                onClick={(e) => void dismiss(e, () => ignoreAlert(a.id))}
              >
                Ignore
              </button>
            </div>
          </li>
          );
        }}
      </For>
    </ul>
  );
}
