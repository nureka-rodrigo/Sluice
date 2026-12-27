// The map on History: how much moved to and from each country in the time on show.
import { Show } from "solid-js";
import type { Places } from "./places";
import NeedsList from "./NeedsList";
import WorldMap from "./WorldMap";

interface Props {
  moved: Places | null;
  /** The time on show, in words. */
  time: string;
  pointed: string | null;
  chosen: ReadonlySet<string>;
  /** There is no country list. */
  missing: boolean;
  onPoint: (code: string | null) => void;
  onPick: (code: string) => void;
}

export default function PastMap(props: Props) {
  return (
    <>
      <WorldMap
        open={null}
        moved={props.moved}
        home={null}
        time={props.time}
        pointed={props.pointed}
        chosen={props.chosen}
        onPoint={props.onPoint}
        onPick={props.onPick}
        pickTitle=""
      />
      <Show when={props.missing}>
        <NeedsList />
      </Show>
    </>
  );
}
