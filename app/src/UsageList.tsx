import { createEffect, createMemo, createSignal, For, Show } from "solid-js";
import { backdropClose } from "./backdrop";
import { formatBytes } from "./format";
import { AppsIcon, CloseIcon } from "./icons";
import Loading from "./Loading";
import { barPct, downPct, sharePct, type UsageItem } from "./trafficData";

/** Rows shown on the page; the rest are in the dialog behind "Show all". */
const FIRST_ROWS = 12;

interface Props {
  title: string;
  items: UsageItem[];
  /** Bytes of the whole window: a row's share is measured against it. */
  grand: number;
  /** Show an icon column (apps, and the app behind each host). */
  withIcons: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  /** Called with the apps whose icons the visible rows need. */
  onApps: (apps: { app: string }[]) => void;
  loading: boolean;
  /** Said when there is nothing to list. */
  empty: string;
  /** Keys of the rows the user picked as filters. */
  selected: Set<string>;
  /** A row was clicked: add it to the filters, or take it out. */
  onToggle: (item: UsageItem) => void;
}

/**
 * One usage list: a row per app, host or traffic type with its bytes, and a
 * bar scaled to the largest row, split into the download and upload parts.
 */
export default function UsageList(props: Props) {
  const [open, setOpen] = createSignal(false);
  let dialog!: HTMLDialogElement;
  const backdrop = backdropClose(() => dialog.close());
  let moreBtn!: HTMLButtonElement;
  const first = createMemo(() => props.items.slice(0, FIRST_ROWS));
  const max = createMemo(() => props.items.reduce((n, i) => Math.max(n, i.up + i.down), 0));

  // Icons for the rows on the page, and for every row while the dialog shows them all.
  createEffect(() => {
    if (!props.withIcons) return;
    const apps = new Set<string>();
    for (const i of open() ? props.items : first()) if (i.iconApp !== null) apps.add(i.iconApp);
    props.onApps([...apps].map((app) => ({ app })));
  });

  const show = () => {
    setOpen(true);
    dialog.showModal();
  };

  const rows = (items: () => UsageItem[]) => (
    <ul class="usage">
      <For each={items()}>
        {(item) => (
          <li>
            <button
              type="button"
              class="usage__row"
              // The "Other" app has no executable to filter on.
              disabled={item.key === ""}
              aria-pressed={props.selected.has(item.key)}
              title={`${item.name}: ↓ ${formatBytes(item.down)} · ↑ ${formatBytes(item.up)} · ${sharePct(item, props.grand).toFixed(1)}% of the total${item.key === "" ? "" : "\nClick to filter by this"}`}
              onClick={() => props.onToggle(item)}
            >
              <Show when={props.withIcons}>
                <span class="usage__icon">
                  <Show
                    when={item.iconApp !== null ? props.icons.get(item.iconApp) : null}
                    fallback={<AppsIcon class="app-icon generic" size={20} />}
                  >
                    {(url) => <img class="app-icon" src={url()} width={20} height={20} alt="" />}
                  </Show>
                </span>
              </Show>
              <span class="usage__name">
                <span class="usage__label">{item.name}</span>
                <Show when={item.sub !== ""}>
                  <span class="usage__sub" classList={{ "usage__sub--warn": item.warn }}>{item.sub}</span>
                </Show>
              </span>
              <span class="usage__bytes">{formatBytes(item.up + item.down)}</span>
              <span class="usage__track" aria-hidden="true">
                <span class="usage__fill" style={{ width: `${barPct(item, max())}%` }}>
                  <span class="usage__down" style={{ width: `${downPct(item)}%` }} />
                  <span class="usage__up" />
                </span>
              </span>
            </button>
          </li>
        )}
      </For>
    </ul>
  );

  return (
    <section class="card usage-list" aria-label={props.title}>
      <h2 class="usage-list__title">{props.title}</h2>
      <Show
        when={first().length > 0}
        fallback={<div class="usage-list__empty">{props.loading ? <Loading label={`Reading ${props.title}`} /> : props.empty}</div>}
      >
        {rows(first)}
        <Show when={props.items.length > FIRST_ROWS}>
          <button type="button" class="text-btn usage-list__more" ref={moreBtn} aria-haspopup="dialog" onClick={show}>
            {`Show all ${props.items.length}`}
          </button>
        </Show>
      </Show>

      <dialog
        class="usage-dialog"
        ref={dialog}
        aria-labelledby={`usage-dialog-${titleId(props.title)}`}
        onClose={() => {
          setOpen(false);
          moreBtn?.focus();
        }}
        {...backdrop}
      >
        <div class="usage-dialog__body">
          <div class="usage-dialog__head">
            <h2 class="usage-list__title" id={`usage-dialog-${titleId(props.title)}`}>
              {props.title}
              <span class="usage-dialog__count">{props.items.length}</span>
            </h2>
            <button type="button" class="icon-btn icon-btn--small" aria-label="Close" onClick={() => dialog.close()}>
              <CloseIcon size={20} />
            </button>
          </div>
          <div class="usage-dialog__scroll">
            <Show when={open()}>{rows(() => props.items)}</Show>
          </div>
        </div>
      </dialog>
    </section>
  );
}

/** A title as an id fragment. */
function titleId(title: string): string {
  return title.toLowerCase().replace(/[^a-z0-9]+/g, "-");
}
