// The Block switch of one app.
import { Show } from "solid-js";
import { BLOCK_HINT, limitable, limitOf } from "./limits";
import { changeLimit, limits, pending } from "./limitsStore";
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
  // On only while the block really is in effect.
  const on = () => rule()?.active === true;
  const disabled = () => !props.connected || limits() === null || pending() !== null;
  const change = (block: boolean) =>
    void changeLimit({ kind: block ? "block" : "unblock", app: props.app }, props.name);

  return (
    <Show when={limitable(props.app)}>
      <div class="block">
        <span title={BLOCK_HINT}>
          <Switch
            label={`Block ${props.name}`}
            checked={on()}
            disabled={disabled()}
            onChange={(block, input) => {
              // The flip is undone until the service confirms it.
              input.checked = on();
              change(block);
            }}
          />
        </span>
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
