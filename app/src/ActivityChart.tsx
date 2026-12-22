import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { createEffect, on, onCleanup, onMount } from "solid-js";
import { formatRate } from "./format";
import {
  approach,
  axisRate,
  carryOver,
  easeTop,
  followRange,
  formatAxisTime,
  formatClockSeconds,
  holdScale,
  liveRange,
  peakSince,
  settled,
  trackClock,
  withAlpha,
  yScale,
  type AxisHold,
} from "./live";
import type { Series } from "./store";
import { rateUnit } from "./rateUnitStore";
import { theme } from "./themeStore";

// Thin lines read better against the fill and the grid; uPlot scales this by the display's pixel ratio.
const LINE_WIDTH = 1.2;

// Lines are drawn as monotone curves through the points: no sharp corners, and a curve never rises above
// or dips below the points it joins, so it cannot invent a peak or go under zero.
const smooth = uPlot.paths.spline?.();

// The widest label an axis is likely to need, so the gutter is sized once and the plot does not shift sideways
// when the labels change (the font is monospaced).
const WIDEST_LABEL = "88.88 Mbps";

interface Props {
  series: Series;
  /** A fixed time window, `[from, to]` in unix seconds, for history. Without it the chart follows live samples. */
  window?: [number, number];
  /**
   * With `window`: keep the window's length but slide it along with the clock, ending `lag` seconds
   * ago. For a range that ends now.
   */
  follow?: { span: number; lag: number };
  /** The data is from the previous range and a new one is on its way: dim the chart if that takes a moment. */
  stale?: boolean;
  /** Called with the unix time clicked on the graph. */
  onPick?: (t: number) => void;
}

/** Total download and upload over time. Fills its parent, which must have a size of its own. */
export default function ActivityChart(props: Props) {
  let host!: HTMLDivElement;
  let mount!: HTMLDivElement;
  let plot: uPlot | undefined;
  // The samples' clock against the local one, so the live chart's edge can move between samples.
  let clockOffset: number | null = null;
  // What is drawn now, and the values it is easing towards (live and `follow`: values ease, they do not jump).
  let current: uPlot.AlignedData | undefined;
  let target: uPlot.AlignedData | null = null;
  // The y axis: the scale held between frames, and the top it is easing to (live and `follow`).
  let hold: AxisHold | null = null;
  let shownTop: number | null = null;
  let shownAt = 0;
  // The widest the y axis has needed to be since it was built. It only grows.
  let axisWidth = 0;
  // A static window is drawn once and has no frames to ease over.
  const eased = () => !props.window || !!props.follow;
  const xRange = (): [number, number] => {
    const f = props.follow;
    if (props.window && f) return followRange(Date.now() / 1000, f.span, f.lag);
    return props.window ?? liveRange(Date.now() / 1000, clockOffset);
  };

  // The series are in bits per second. In bytes mode the chart draws them divided by 8, so the axis is in B/s.
  const data = (): uPlot.AlignedData => {
    const { t, down, up } = props.series;
    if (rateUnit() === "bits") return [t, down, up];
    return [t, down.map((v) => v / 8), up.map((v) => v / 8)];
  };

  function build() {
    plot?.destroy();
    const css = getComputedStyle(host);
    const token = (name: string) => css.getPropertyValue(name).trim();
    const down = token("--sluice-down");
    const up = token("--sluice-up");
    const text = token("--md-sys-color-on-surface-variant");
    const grid = token("--md-sys-color-outline-variant");
    const font = `11px ${token("--md-ref-typeface-mono")}`;
    // The y scale for the current peak; set when uPlot asks for the range, read for the splits.
    const unit = rateUnit();
    let scale = yScale(0, unit);
    hold = null;
    shownTop = null;
    axisWidth = 0;

    const axis = { stroke: text, font, grid: { stroke: grid, width: 1 }, ticks: { show: false } };
    plot = new uPlot(
      {
        width: Math.max(host.clientWidth, 1),
        height: Math.max(host.clientHeight, 1),
        // Room above and to the right so the top label and the last time label are not clipped.
        padding: [10, 36, 0, 0],
        legend: { show: false },
        cursor: { show: false },
        select: { show: false, left: 0, top: 0, width: 0, height: 0 },
        scales: {
          x: {
            // History is a fixed window. Live is a fixed span that ends at "now" and is moved every frame.
            range: xRange,
          },
          y: {
            range: (_u, _min, max) => {
              if (!eased() || !current) {
                scale = yScale(max ?? 0, unit);
                return [0, scale.top];
              }
              // Fit what is in view and what is about to scroll in, so the axis has settled by the time a peak arrives.
              const peak = peakSince(current[0] as number[], [current[1] as number[], current[2] as number[]], xRange()[0]);
              const now = performance.now();
              hold = holdScale(hold, peak, unit, now);
              scale = hold.scale;
              shownTop = easeTop(shownTop, scale.top, now - shownAt);
              shownAt = now;
              return [0, shownTop];
            },
          },
        },
        axes: [
          {
            ...axis,
            grid: { show: false },
            size: 40,
            gap: 12,
            space: 90,
            values: (_u, splits) => {
              const w = props.window;
              return splits.map((t) => (w ? formatAxisTime(t, w[1] - w[0]) : formatClockSeconds(t)));
            },
          },
          {
            ...axis,
            gap: 8,
            // 4 to 6 gridlines from 0 to the top, whatever the size of the chart. While the top eases to a new
            // scale, the lines of that scale slide along with it.
            splits: (_u, _axis, _min, max) => Array.from({ length: Math.floor(max / scale.step + 1e-6) + 1 }, (_, i) => i * scale.step),
            values: (_u, splits) => splits.map((v) => axisRate(v, scale.top, unit)),
            size: (self, values) => {
              const widest = (values ?? []).reduce((a, v) => (v.length > a.length ? v : a), WIDEST_LABEL);
              // uPlot keeps its own (pixel-ratio scaled) font on this context:
              // measure with the CSS-px font, then put the old font back. The
              // width is already in CSS px.
              const prev = self.ctx.font;
              self.ctx.font = font;
              const w = self.ctx.measureText(widest).width;
              self.ctx.font = prev;
              axisWidth = Math.max(axisWidth, Math.ceil(w + 8 + 4));
              return axisWidth;
            },
          },
        ],
        series: [
          {},
          { label: "Download", stroke: down, width: LINE_WIDTH, fill: withAlpha(down, 0.2), paths: smooth, pxAlign: 0, points: { show: false } },
          { label: "Upload", stroke: up, width: LINE_WIDTH, paths: smooth, pxAlign: 0, points: { show: false } },
        ],
      },
      (current = data()),
      mount,
    );
    const drawn = plot;
    let pressed = 0;
    drawn.over.addEventListener("pointerdown", (e) => (pressed = e.clientX));
    drawn.over.addEventListener("click", (e) => {
      // Not the end of a drag, nor the second half of a double click.
      if (e.detail > 1 || Math.abs(e.clientX - pressed) > 4) return;
      props.onPick?.(drawn.posToVal(e.offsetX, "x"));
    });
    target = null;
  }

  // Colours come from the theme, so rebuild when it changes (not on the media query).
  createEffect(on([theme, rateUnit], build));
  // Another kind of chart or range has a scale of its own: do not hold on to the old one.
  createEffect(
    on(
      () => (props.window ? (props.follow ? `follow ${props.follow.span}` : "static") : "live"),
      () => {
        hold = null;
        shownTop = null;
      },
      { defer: true },
    ),
  );
  createEffect(() => {
    // A new window needs the scales worked out again, which setData does.
    void props.window;
    const t = props.series.t;
    if (t.length > 0) clockOffset = trackClock(clockOffset, t[t.length - 1], Date.now() / 1000);
    const next = data();
    if (plot && current && eased()) {
      // Ease towards the new values instead of jumping: a bucket still filling rises to its height, and a new
      // point grows from the last one. The line is then never reshaped in one step, even out of view.
      const [t, d, u] = next as [number[], number[], number[]];
      const [pt, pd, pu] = current as [number[], number[], number[]];
      current = [t, carryOver(pt, pd, t, d), carryOver(pt, pu, t, u)];
      target = next;
    } else {
      target = null;
      current = next;
      plot?.setData(next);
    }
  });

  // Every frame: ease the values towards their targets, and slide the x range along with the clock, so the
  // curve scrolls left continuously and old points leave at the left edge, rather than stepping once a second.
  let frame = 0;
  let lastFrame = 0;
  const scroll = (now: number) => {
    frame = requestAnimationFrame(scroll);
    const dt = lastFrame ? now - lastFrame : 0;
    lastFrame = now;
    if (!plot || !eased()) return;
    if (target && current) {
      const [t, d, u] = target as [number[], number[], number[]];
      const [, sd, su] = current as [number[], number[], number[]];
      const nd = approach(sd, d, dt);
      const nu = approach(su, u, dt);
      if (settled(nd, d) && settled(nu, u)) {
        current = target;
        target = null;
      } else {
        current = [t, nd, nu];
      }
      // setData works the scales out again, which puts the x range at the clock too.
      plot.setData(current);
      return;
    }
    const [min, max] = xRange();
    plot.setScale("x", { min, max });
  };

  onMount(() => {
    frame = requestAnimationFrame(scroll);
    onCleanup(() => cancelAnimationFrame(frame));
    const ro = new ResizeObserver(() => {
      plot?.setSize({ width: Math.max(host.clientWidth, 1), height: Math.max(host.clientHeight, 1) });
    });
    ro.observe(host);
    onCleanup(() => ro.disconnect());
  });
  onCleanup(() => plot?.destroy());

  const label = () => {
    const { down, up } = props.series;
    if (down.length === 0) return "Network activity: no data yet";
    if (props.window) return "Network activity over the selected range";
    const d = formatRate(down[down.length - 1] / 8, rateUnit());
    const u = formatRate(up[up.length - 1] / 8, rateUnit());
    return `Network activity. Now: download ${d}, upload ${u}`;
  };

  return (
    <div class="chart" classList={{ "chart--stale": props.stale, "chart--pick": props.onPick !== undefined }} ref={host} role="img" aria-label={label()}>
      <div class="chart__plot" ref={mount} />
    </div>
  );
}
