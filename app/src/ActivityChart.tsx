import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { createEffect, on, onCleanup, onMount } from "solid-js";
import { formatRate } from "./format";
import { axisRate, blend, carryOver, followRange, formatAxisTime, formatClockSeconds, liveRange, trackClock, withAlpha, yScale } from "./live";
import type { Series } from "./store";
import { rateUnit } from "./rateUnitStore";
import { theme } from "./themeStore";

// Thin lines read better against the fill and the grid; uPlot scales this by the display's pixel ratio.
const LINE_WIDTH = 1.2;

// Lines are drawn as monotone curves through the points: no sharp corners, and a curve never rises above
// or dips below the points it joins, so it cannot invent a peak or go under zero.
const smooth = uPlot.paths.spline?.();

/** How long a changed value takes to ease to its new height, in milliseconds. */
const TWEEN_MS = 600;

interface Props {
  series: Series;
  /** A fixed time window, `[from, to]` in unix seconds, for history. Without it the chart follows live samples. */
  window?: [number, number];
  /**
   * With `window`: keep the window's length but slide it along with the clock, ending `lag` seconds
   * ago, and ease changed values instead of jumping. For a range that ends now.
   */
  follow?: { span: number; lag: number };
  /** The data is from the previous range and a new one is on its way: dim the chart if that takes a moment. */
  stale?: boolean;
}

/** Total download and upload over time. Fills its parent, which must have a size of its own. */
export default function ActivityChart(props: Props) {
  let host!: HTMLDivElement;
  let mount!: HTMLDivElement;
  let plot: uPlot | undefined;
  // The samples' clock against the local one, so the live chart's edge can move between samples.
  let clockOffset: number | null = null;
  // What is drawn now, and the move towards new values in progress (for `follow`).
  let current: uPlot.AlignedData | undefined;
  let anim: { from: uPlot.AlignedData; to: uPlot.AlignedData; start: number } | null = null;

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
            range: () => {
              const f = props.follow;
              if (props.window && f) return followRange(Date.now() / 1000, f.span, f.lag);
              return props.window ?? liveRange(Date.now() / 1000, clockOffset);
            },
          },
          y: {
            range: (_u, _min, max) => {
              scale = yScale(max ?? 0, unit);
              return [0, scale.top];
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
            // 4 to 6 gridlines from 0 to the top, whatever the size of the chart.
            splits: () => Array.from({ length: Math.round(scale.top / scale.step) + 1 }, (_, i) => i * scale.step),
            values: (_u, splits) => splits.map((v) => axisRate(v, scale.top, unit)),
            size: (self, values) => {
              const widest = (values ?? []).reduce((a, v) => (v.length > a.length ? v : a), "");
              // uPlot keeps its own (pixel-ratio scaled) font on this context:
              // measure with the CSS-px font, then put the old font back. The
              // width is already in CSS px.
              const prev = self.ctx.font;
              self.ctx.font = font;
              const w = self.ctx.measureText(widest).width;
              self.ctx.font = prev;
              return Math.ceil(w + 8 + 4);
            },
          },
        ],
        series: [
          {},
          { label: "Download", stroke: down, width: LINE_WIDTH, fill: withAlpha(down, 0.2), paths: smooth, points: { show: false } },
          { label: "Upload", stroke: up, width: LINE_WIDTH, paths: smooth, points: { show: false } },
        ],
      },
      (current = data()),
      mount,
    );
    anim = null;
  }

  // Colours come from the theme, so rebuild when it changes (not on the media query).
  createEffect(on([theme, rateUnit], build));
  createEffect(() => {
    // A new window needs the scales worked out again, which setData does.
    void props.window;
    const t = props.series.t;
    if (t.length > 0) clockOffset = trackClock(clockOffset, t[t.length - 1], Date.now() / 1000);
    const next = data();
    if (plot && props.follow && props.window && current) {
      // Ease the values that changed (the bucket still filling) instead of jumping to them.
      const [t, d, u] = next as [number[], number[], number[]];
      const [pt, pd, pu] = current as [number[], number[], number[]];
      anim = { from: [t, carryOver(pt, pd, t, d), carryOver(pt, pu, t, u)], to: next, start: performance.now() };
    } else {
      anim = null;
      current = next;
      plot?.setData(next);
    }
  });

  // Live: slide the x range along with the clock on every frame, so the curve scrolls
  // left continuously and old points leave at the left edge, rather than stepping once a second.
  let frame = 0;
  const scroll = () => {
    frame = requestAnimationFrame(scroll);
    if (!plot) return;
    if (props.window && props.follow) {
      if (anim) {
        const p = Math.min(1, (performance.now() - anim.start) / TWEEN_MS);
        const e = 1 - (1 - p) ** 3;
        const [t, d, u] = anim.to as [number[], number[], number[]];
        const [, fd, fu] = anim.from as [number[], number[], number[]];
        current = [t, blend(fd, d, e), blend(fu, u, e)];
        // setData works the scales out again, which puts the x range at the clock too.
        plot.setData(current);
        if (p >= 1) anim = null;
      } else {
        const [min, max] = followRange(Date.now() / 1000, props.follow.span, props.follow.lag);
        plot.setScale("x", { min, max });
      }
      return;
    }
    if (props.window) return;
    const [min, max] = liveRange(Date.now() / 1000, clockOffset);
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
    <div class="chart" classList={{ "chart--stale": props.stale }} ref={host} role="img" aria-label={label()}>
      <div class="chart__plot" ref={mount} />
    </div>
  );
}
