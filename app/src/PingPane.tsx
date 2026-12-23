// Whether a lag or a drop was the Wi-Fi or beyond it: the way out as a line, and its last hour.
import { invoke } from "@tauri-apps/api/core";
import { createSignal, For, Show } from "solid-js";
import { WayIcon } from "./icons";
import { dropoutText, hourPath, hourText, links, lostMinutes, minuteText, msText, pingSign, type Link } from "./ping";
import { followPing, ping, readPing } from "./pingStore";
import { SETTINGS } from "./settingList";
import { Pane, Sign } from "./Split";
import Toggle from "./Toggle";

const W = 600;
const H = 48;
/** Dropouts listed before a line says how many more there were. */
const SHOWN = 4;

export default function PingPane() {
  followPing();
  const [error, setError] = createSignal<string | null>(null);
  const set = (on: boolean) => {
    setError(null);
    void invoke("ping_set", { on })
      .catch(() => setError("Could not change the setting."))
      .then(readPing);
  };
  const minutes = () => ping()?.minutes ?? [];
  const last = () => ping()?.last ?? null;
  const way = () => links(last(), ping()?.unanswered ?? false);
  const nowS = () => Date.now() / 1000;
  // The minute the pointer is on.
  const [pointed, setPointed] = createSignal<number | null>(null);
  const point = (e: PointerEvent & { currentTarget: SVGSVGElement }) => {
    const box = e.currentTarget.getBoundingClientRect();
    setPointed(Math.min(59, Math.max(0, Math.floor(((e.clientX - box.left) / box.width) * 60))));
  };

  return (
    <Pane title={SETTINGS.ping.label} setting="ping">
      <Sign icon={WayIcon} name={SETTINGS.ping.label} says={pingSign(ping())} flows />
      <Toggle
        label="Watch the connection"
        note="Pings your router and 1.1.1.1, a Cloudflare server, every 5 seconds while Sluice is open or in the tray. While it is off, nothing is sent."
        checked={ping()?.on ?? false}
        disabled={ping() === null}
        trouble={error()}
        onChange={set}
      />
      <Show when={ping()?.on}>
        <ol class="wayout" aria-label="The way out">
          <Stop name="This PC" />
          <Stop name="Router" link={way().router} ms={last() && msText(last()!.router_ms)} />
          <Stop name="Internet" link={way().internet} ms={last() && msText(last()!.internet_ms)} />
        </ol>
        <Show when={ping()?.unanswered}>
          <p class="note">1.1.1.1 has not answered a ping on this network. Some networks let none through.</p>
        </Show>
        <div>
          <svg
            class="hour__graph"
            viewBox={`0 0 ${W} ${H}`}
            preserveAspectRatio="none"
            role="img"
            aria-label={`The last hour: ${hourText(minutes())}`}
            onPointerMove={point}
            onPointerLeave={() => setPointed(null)}
          >
            <path d={hourPath(minutes(), nowS(), W, H)} />
            <For each={lostMinutes(minutes(), nowS())}>
              {(i) => <rect class="hour__lost" x={(i * W) / 60 + 1} y="0" width={W / 60 - 2} height={H} />}
            </For>
            <Show when={pointed() !== null}>
              <rect class="hour__at" x={(pointed()! * W) / 60} y="0" width={W / 60} height={H} />
            </Show>
          </svg>
          <p class="hour__says" aria-hidden="true">
            <Show when={pointed() !== null} fallback={<>Last hour: {hourText(minutes())}</>}>
              {minuteText(minutes(), pointed()!, nowS())}
            </Show>
          </p>
        </div>
        <Show when={(ping()?.dropouts.length ?? 0) > 0} fallback={<p class="note">No dropouts in the last day.</p>}>
          <h3 class="pane__sub">Dropouts in the last day</h3>
          <ul class="drops">
            {/* By their words, so that a new reading does not rebuild those that are the same. */}
            <For each={ping()!.dropouts.slice(0, SHOWN).map(dropoutText)}>{(text) => <li>{text}</li>}</For>
          </ul>
          <Show when={ping()!.dropouts.length > SHOWN}>
            <p class="note">and {ping()!.dropouts.length - SHOWN} more</p>
          </Show>
        </Show>
      </Show>
    </Pane>
  );
}

function Stop(props: { name: string; link?: Link; ms?: string | null }) {
  return (
    <li class={`wayout__stop ${props.link ? `wayout__stop--${props.link}` : ""}`}>
      <span>{props.name}</span>
      <Show when={props.link}>
        <span class="flow wayout__ms">{props.ms ?? "\u00a0"}</span>
      </Show>
    </li>
  );
}
