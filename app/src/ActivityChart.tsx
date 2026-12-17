import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";
import { createEffect, on, onCleanup, onMount } from "solid-js";
import { formatRate } from "./format";
import { formatClockSeconds, niceCeil, withAlpha } from "./live";
import type { Series } from "./store";
import { theme } from "./themeStore";

const MIN_SPAN_S = 60;
const MIN_TOP_BPS = 80_000;

/** Total download and upload over time. Fills its parent, which must have a size of its own. */
export default function ActivityChart(props: { series: Series }) {
  let host!: HTMLDivElement;
  let mount!: HTMLDivElement;
  let plot: uPlot | undefined;

  const data = (): uPlot.AlignedData => [props.series.t, props.series.down, props.series.up];

  function build() {
    plot?.destroy();
    const css = getComputedStyle(host);
    const token = (name: string) => css.getPropertyValue(name).trim();
    const down = token("--sluice-down");
    const up = token("--sluice-up");
    const text = token("--md-sys-color-on-surface-variant");
    const grid = token("--md-sys-color-outline-variant");
    const font = `11px ${token("--md-ref-typeface-mono")}`;

    const axis = { stroke: text, font, grid: { stroke: grid, width: 1 }, ticks: { show: false } };
    plot = new uPlot(
      {
        width: Math.max(host.clientWidth, 1),
        height: Math.max(host.clientHeight, 1),
        legend: { show: false },
        cursor: { show: false },
        select: { show: false, left: 0, top: 0, width: 0, height: 0 },
        scales: {
          x: {
            // Grow leftwards from "now" until a full window of samples exists.
            range: () => {
              const t = props.series.t;
              const hi = t.length ? t[t.length - 1] : Date.now() / 1000;
              const lo = t.length ? t[0] : hi;
              return [hi - Math.max(MIN_SPAN_S, hi - lo), hi];
            },
          },
          y: { range: (_u, _min, max) => [0, niceCeil(Math.max(max ?? 0, MIN_TOP_BPS))] },
        },
        axes: [
          {
            ...axis,
            grid: { show: false },
            size: 30,
            space: 90,
            values: (_u, splits) => splits.map(formatClockSeconds),
          },
          {
            ...axis,
            gap: 8,
            // Rates are in bits per second here; formatRate takes bytes.
            values: (_u, splits) => splits.map((v) => formatRate(v / 8)),
            size: (self, values) => {
              const widest = (values ?? []).reduce((a, v) => (v.length > a.length ? v : a), "");
              self.ctx.font = font;
              return Math.ceil(self.ctx.measureText(widest).width / devicePixelRatio + 8 + 4);
            },
          },
        ],
        series: [
          {},
          { label: "Download", stroke: down, width: 2, fill: withAlpha(down, 0.2), points: { show: false } },
          { label: "Upload", stroke: up, width: 2, dash: [6, 4], points: { show: false } },
        ],
      },
      data(),
      mount,
    );
  }

  // Colours come from the theme, so rebuild when it changes (not on the media query).
  createEffect(on(theme, build));
  createEffect(() => plot?.setData(data()));

  onMount(() => {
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
    const d = formatRate(down[down.length - 1] / 8);
    const u = formatRate(up[up.length - 1] / 8);
    return `Network activity. Now: download ${d}, upload ${u}`;
  };

  return (
    <div class="chart" ref={host} role="img" aria-label={label()}>
      <div class="chart__plot" ref={mount} />
    </div>
  );
}
