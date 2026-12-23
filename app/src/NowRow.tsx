// An app with its gate and its speed now.
import { createMemo, Show } from "solid-js";
import { formatBytes } from "./format";
import { gateFor } from "./gateStore";
import { SPAN_S } from "./nowApps";
import type { Stream } from "./picture/streams";
import { sparkLine } from "./picture/table";
import Rate from "./Rate";
import { Lane, type Spot } from "./Stage";
import type { Rate as Speed } from "./types";

/** Seconds in a line of the table. */
const LINE_S = 60;
const LINE = { width: 240, height: 28 };

interface Props {
  spot: Spot;
  rate: Speed | undefined;
  stream: Stream | undefined;
  /** Bytes of today, where they are shown. */
  today?: number | null;
  onOpen: (app: string, name: string) => void;
}

export default function NowRow(props: Props) {
  const { spot } = props;
  const rate = () => props.rate ?? { down_bps: 0, up_bps: 0 };
  /** The direction that matters for this app, by the time in sight, so that it does not flip each second. */
  const way = createMemo(() => {
    const s = props.stream;
    if (!s) return rate().up_bps > rate().down_bps ? "up" : "down";
    const sum = (values: number[]) => values.slice(-SPAN_S).reduce((n, v) => n + v, 0);
    return sum(s.up) > sum(s.down) ? "up" : "down";
  });
  const silent = () => rate().down_bps + rate().up_bps === 0;
  return (
    <Lane
      spot={spot}
      icon={spot.key}
      gate
      silent={silent()}
      title={spot.key}
      onOpen={spot.key === "" ? undefined : () => props.onOpen(spot.key, spot.name())}
      figure={
        <Show when={!(gateFor(spot.key, spot.cut()).on && silent())}>
          <Rate bps={way() === "up" ? rate().up_bps : rate().down_bps} way={way()} />
        </Show>
      }
      figures={
        <>
          <Rate bps={rate().down_bps} way="down" />
          <Rate bps={rate().up_bps} way="up" />
        </>
      }
      cells={
        <>
          <span role="cell" class="lane__line"><Line stream={props.stream} /></span>
          <span role="cell"><Rate bps={rate().down_bps} /></span>
          <span role="cell"><Rate bps={rate().up_bps} /></span>
          <span role="cell" class="flow">{props.today == null ? "" : formatBytes(props.today)}</span>
        </>
      }
    />
  );
}

/** An app's last minute, small. Both directions share one scale. */
function Line(props: { stream: Stream | undefined }) {
  const last = (values: number[] | undefined) => values?.slice(-LINE_S) ?? [];
  const peak = () => Math.max(0, ...last(props.stream?.down), ...last(props.stream?.up));
  const path = (values: number[] | undefined) => sparkLine(last(values), LINE_S, LINE, peak());
  return (
    <svg class="line" viewBox={`0 -1 ${LINE.width} ${LINE.height + 2}`} preserveAspectRatio="none" aria-hidden="true">
      <path class="line__down" d={path(props.stream?.down)} />
      <path class="line__up" d={path(props.stream?.up)} />
    </svg>
  );
}
