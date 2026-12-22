// The Block switch of one app.
import { Show } from "solid-js";
import { BLOCK_HINT, limitable, limitOf } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
import { STUCK_NOTE, waitingText } from "./schedule";
import { Switch } from "./SettingsParts";

interface Props {
  app: string;
  name: string;
  connected: boolean;
  /** Just the switch, where there is no room to say a block is off. */
  compact?: boolean;
}

export default function BlockSwitch(props: Props) {
  const rule = () => limitOf(limits(), props.app);
  // On only while the block really is in effect, or waits for its time, which
  // looks different.
  const waiting = () => rule()?.blocked === true && rule()?.waiting === true;
  const on = () => rule()?.active === true || waiting();
  const times = () => {
    const schedule = rule()?.schedule;
    if (!waiting()) return undefined;
    // Still on after its hours: say so, as the switch alone would not.
    if (rule()?.active) return STUCK_NOTE;
    return schedule ? waitingText(schedule) : undefined;
  };
  const disabled = () => !props.connected || limits() === null || pending() !== null;
  const change = (block: boolean) =>
    void changeLimit({ kind: block ? "block" : "unblock", app: props.app }, props.name);

  return (
    <Show when={limitable(props.app)}>
      <div class="block">
        <span title={times() ?? BLOCK_HINT} classList={{ "block__waiting": waiting() && !rule()?.active }}>
          <Switch
            label={times() ? `Block ${props.name}. ${times()}` : `Block ${props.name}`}
            checked={on()}
            disabled={disabled()}
            onChange={(block, input) => {
              // The flip is undone until the service confirms it.
              input.checked = on();
              change(block);
            }}
          />
        </span>
        <Show when={!props.compact && times()}>
          <span class="block__times">{times()}</span>
        </Show>
        <Show when={!props.compact && rule()?.blocked && !on()}>
          <span class="block__off">Block is not in effect</span>
          <button type="button" class="text-btn block__remove" disabled={disabled()} onClick={() => change(false)}>
            Remove
          </button>
        </Show>
      </div>
    </Show>
  );
}
