import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import {
  emptyMessage,
  filterConnections,
  formatAge,
  groupByApp,
  holdOrder,
  keyConnections,
  shownPort,
  sortConnections,
  stateLabel,
  toggleApp,
  visibleRows,
  type AppGroup,
  type SortKey,
  isServiceHost,
  nameServices,
  nameTip,
} from "../connections";
import { connectionStream } from "../connectionsStream";
import { hostPingText, type HostPing } from "../ping";
import { demoConnections } from "../demo";
import { formatRate } from "../format";
import { rateUnit } from "../rateUnitStore";
import Loading from "../Loading";
import PingCard from "./PingCard";
import { countryName, countryOf, isListed } from "../lists";
import { blockList, countryList } from "../listsStore";
import { CheckIcon, ChevronIcon } from "../icons";
import { avatarLetter } from "../live";
import type { Connection, ConnectionsFrame } from "../types";

interface Props {
  /** The top-bar search. */
  query: string;
  /** The service is running and speaking our protocol; the stream says nothing about that. */
  connected: boolean;
  /** False in a plain browser, where the rows are made up. */
  inTauri: boolean;
  /** App id -> PNG data URL, or null when the executable has no usable icon. */
  icons: Map<string, string | null>;
  /** Called with each new frame's rows, so the app can fetch icons it has not seen. */
  onRows: (rows: Connection[]) => void;
}

type Entry =
  | { id: string; kind: "row"; row: Connection }
  | { id: string; kind: "group"; group: AppGroup };

const COLUMNS: { key: SortKey; label: string; num?: boolean; cls?: string; first: "asc" | "desc" }[] = [
  { key: "app", label: "App", first: "asc" },
  { key: "host", label: "Remote host", first: "asc" },
  { key: "port", label: "Port", first: "asc" },
  { key: "proto", label: "Proto", cls: "conn__proto", first: "asc" },
  { key: "state", label: "State", cls: "conn__state", first: "asc" },
  { key: "down", label: "↓ Down", num: true, first: "desc" },
  { key: "up", label: "↑ Up", num: true, first: "desc" },
  { key: "open", label: "Open", num: true, first: "desc" },
];

const proto = (c: Connection) => (c.transport === "tcp" ? "TCP" : "UDP");

/** Rates of a connection that carries none (listening or closed) show a dash. */
const quiet = (c: Connection) => c.state === "closed" || c.state === "listening";

function Chip(props: { label: string; on: boolean; onToggle: () => void }) {
  return (
    <button type="button" class="filter-chip" aria-pressed={props.on} onClick={props.onToggle}>
      <Show when={props.on}>
        <CheckIcon size={18} />
      </Show>
      {props.label}
    </button>
  );
}

export default function Connections(props: Props) {
  const [frame, setFrame] = createSignal<ConnectionsFrame | null>(null);
  const [sortKey, setSortKey] = createSignal<SortKey>("down");
  const [sortDir, setSortDir] = createSignal<"asc" | "desc">("desc");
  const [tcp, setTcp] = createSignal(true);
  const [udp, setUdp] = createSignal(true);
  const [internet, setInternet] = createSignal(true);
  const [local, setLocal] = createSignal(true);
  const [grouped, setGrouped] = createSignal(false);
  // Apps whose connections are folded away under their header.
  const [collapsed, setCollapsed] = createSignal<ReadonlySet<string>>(new Set());

  const accept = (f: ConnectionsFrame) => {
    if (!Array.isArray(f?.rows)) return;
    setFrame(f);
    props.onRows(f.rows);
  };

  // The stream runs only while this view is mounted and the window is shown.
  onMount(() => {
    if (props.inTauri) {
      void countryList.load();
      void blockList.load();
    }
    if (!props.inTauri) {
      accept(demoConnections());
      const id = setInterval(() => accept(demoConnections()), 1000);
      onCleanup(() => clearInterval(id));
      return;
    }

    const stream = connectionStream(
      {
        listen: (onFrame) => listen<ConnectionsFrame>("connections", (e) => onFrame(e.payload)),
        start: () => invoke("connections_start"),
        stop: () => invoke("connections_stop"),
        hidden: () => document.hidden,
      },
      accept,
    );
    const onVisibility = () => stream.visibilityChanged();
    document.addEventListener("visibilitychange", onVisibility);
    stream.mount();
    onCleanup(() => {
      document.removeEventListener("visibilitychange", onVisibility);
      stream.unmount();
    });
  });

  // By address, so a result stays with its rows from frame to frame.
  const [pings, setPings] = createSignal<ReadonlyMap<string, HostPing>>(new Map());
  const keepPing = (ip: string, result: HostPing) => setPings((m) => new Map(m).set(ip, result));
  // The last result, read out once rather than by every row that shares the address.
  const [said, setSaid] = createSignal("");
  const pingHost = (ip: string, host: string) => {
    if (pings().get(ip) === "wait") return;
    keepPing(ip, "wait");
    const done = (result: HostPing) => {
      keepPing(ip, result);
      setSaid(`${host}: ${hostPingText(result)}`);
    };
    invoke<number | null>("ping_host", { ip }).then(done, () => done("failed"));
  };

  // Rows from before the service went away would look like a live list.
  createEffect(on(() => props.connected, (c) => !c && setFrame(null), { defer: true }));

  const shown = () => (props.connected ? frame() : null);
  // Which services each svchost process runs. Those of a process that has gone
  // are kept, for its rows that are still fading out.
  const [services, setServices] = createSignal<ReadonlyMap<number, string[]>>(new Map());
  let asking = false;
  let asked = 0;
  const loadServices = () => {
    if (!props.inTauri || !props.connected || document.hidden || asking) return;
    asking = true;
    asked = Date.now();
    invoke<Record<string, string[]>>("service_names")
      .then(
        (names) => setServices((old) => new Map([...old, ...Object.entries(names).map(([pid, list]) => [Number(pid), list] as const)])),
        () => {},
      )
      .finally(() => (asking = false));
  };
  onMount(() => {
    const timer = setInterval(loadServices, 10_000);
    onCleanup(() => clearInterval(timer));
  });
  // A process not listed yet is asked about at once, at most once a second.
  createEffect(() => {
    const unknown = shown()?.rows.some((c) => isServiceHost(c) && !services().has(c.pid));
    if (unknown && Date.now() - asked > 1_000) loadServices();
  });
  const named = createMemo(() => nameServices(shown()?.rows ?? [], services()));
  // What the downloaded lists say of each row, once there are any.
  const located = createMemo(() => {
    const countries = countryList.state().data;
    const hosts = blockList.state().data;
    if (!countries && !hosts) return named();
    return named().map((c) => {
      const country = countries && c.scope === "internet" && c.remote_ip !== null ? countryOf(countries, c.remote_ip) : null;
      const listed = !!hosts && c.host !== null && isListed(hosts, c.host);
      return country === null && !listed ? c : { ...c, country: country ?? undefined, listed };
    });
  });
  const filtered = createMemo(() =>
    filterConnections(located(), { text: props.query, tcp: tcp(), udp: udp(), internet: internet(), local: local() }),
  );
  const sorted = createMemo(() => sortConnections(filtered(), sortKey(), sortDir()));

  const entries = createMemo<Entry[]>(() => {
    const keyed = keyConnections(sorted());
    if (!grouped()) return keyed.map((k) => ({ id: k.id, kind: "row", row: k.row }));
    // Rows keep their id and order; each app's rows follow its header.
    const ids = new Map(keyed.map((k) => [k.row, k.id]));
    return groupByApp(sorted()).flatMap<Entry>((g) => [
      { id: `g|${g.key}`, kind: "group", group: g },
      ...visibleRows(g, collapsed()).map((row): Entry => ({ id: ids.get(row)!, kind: "row", row })),
    ]);
  });
  // "Collapse all" until every app showing is already folded, then "Expand all".
  const everyAppCollapsed = createMemo(() => {
    const apps = groupByApp(sorted()).map((g) => g.key);
    return apps.length > 0 && apps.every((a) => collapsed().has(a));
  });
  const toggleAll = () =>
    setCollapsed(everyAppCollapsed() ? new Set<string>() : new Set<string>(groupByApp(sorted()).map((g) => g.key)));
  const byId = createMemo(() => new Map(entries().map((e) => [e.id, e])));
  // The order holds while a ping button is aimed at, so that it does not move away.
  const [pointed, setPointed] = createSignal(false);
  const [focused, setFocused] = createSignal(false);
  const order = createMemo<{ shape: string; ids: string[] }>((prev) => {
    const next = entries().map((e) => e.id);
    // A change the user asked for is shown at once, held or not.
    const shape = JSON.stringify([props.connected, props.query, tcp(), udp(), internet(), local(), sortKey(), sortDir(), grouped(), [...collapsed()]]);
    const hold = (pointed() || focused()) && prev?.shape === shape;
    // New rows wait while grouped: at the end they would sit under another app.
    return { shape, ids: hold ? (grouped() ? prev.ids : holdOrder(prev.ids, next)) : next };
  });
  const ids = () => order().ids;

  const now = () => frame()?.unix_ms ?? 0;
  const omitted = () => shown()?.omitted ?? 0;

  const emptyText = () => emptyMessage(props.connected, props.query, (shown()?.rows.length ?? 0) > 0);
  // Connected, but the first frame has not arrived: "No open connections" would be a guess.
  const loading = () => props.connected && shown() === null;
  const emptyContent = () => (loading() ? <Loading label="Reading connections" /> : emptyText());

  const sortBy = (key: SortKey, first: "asc" | "desc") => {
    if (sortKey() === key) {
      setSortDir(sortDir() === "asc" ? "desc" : "asc");
    } else {
      setSortKey(key);
      setSortDir(first);
    }
  };
  const ariaSort = (key: SortKey) =>
    sortKey() === key ? (sortDir() === "asc" ? "ascending" : "descending") : "none";

  const Avatar = (p: { app: string; name: string }) => (
    <span class="avatar" aria-hidden="true">
      <Show when={props.icons.get(p.app)} fallback={avatarLetter(p.name)}>
        {(url) => <img src={url()} width={24} height={24} alt="" />}
      </Show>
    </span>
  );

  // Rows and headers keep their DOM from frame to frame: <For> matches them by id, and each
  // reads its current data from `byId`. It holds the last value, because a line removed this
  // frame can be read once more before it is disposed.
  const entryOf = <K extends Entry["kind"]>(id: string) =>
    createMemo<Extract<Entry, { kind: K }> | undefined>(
      (prev) => (byId().get(id) as Extract<Entry, { kind: K }> | undefined) ?? prev,
    );

  const GroupLine = (p: { id: string }) => {
    const entry = entryOf<"group">(p.id);
    return (
      <Show when={entry()}>
        {(e) => <GroupCells group={e().group} />}
      </Show>
    );
  };

  const GroupCells = (p: { group: AppGroup }) => (
    // The whole header toggles; the button in it is the keyboard and screen-reader handle,
    // and its click bubbles up here, so one press flips the group once.
    <tr class="conn__group" onClick={() => setCollapsed(toggleApp(collapsed(), p.group.key))}>
      <td class="conn__app">
        <button
          type="button"
          class="conn__toggle"
          aria-expanded={!collapsed().has(p.group.key)}
          aria-label={`${collapsed().has(p.group.key) ? "Expand" : "Collapse"} ${p.group.name}, ${p.group.count} ${
            p.group.count === 1 ? "connection" : "connections"
          }`}
        >
          <ChevronIcon size={18} class="conn__chev" />
          <span class="conn__who">
            <Avatar app={p.group.app} name={p.group.name} />
            <span class="conn__name" title={nameTip(p.group)}>{p.group.name}</span>
          </span>
        </button>
      </td>
      <td colSpan={2} class="conn__count">
        {p.group.count} {p.group.count === 1 ? "connection" : "connections"}
      </td>
      <td class="conn__proto" />
      <td class="conn__state" />
      <td class="num down">{formatRate(p.group.down, rateUnit())}</td>
      <td class="num up">{formatRate(p.group.up, rateUnit())}</td>
      <td class="num" />
    </tr>
  );

  const RowLine = (p: { id: string }) => {
    const entry = entryOf<"row">(p.id);
    return (
      <Show when={entry()}>
        {(e) => <RowCells c={e().row} />}
      </Show>
    );
  };

  // Pings the address of its row. Only on the internet, and only on a click.
  const PingButton = (p: { c: Connection }) => {
    const host = () => p.c.host ?? p.c.remote_ip ?? "";
    const result = () => pings().get(p.c.remote_ip ?? "");
    return (
      <Show when={props.inTauri && p.c.scope === "internet"}>
        <button
          type="button"
          class="conn__ping"
          classList={{ "conn__ping--done": result() !== undefined }}
          title="Send 3 pings to this address. Many servers do not answer them."
          aria-label={result() === undefined ? `Ping ${host()}` : `Ping ${host()}, ${hostPingText(result())}`}
          onClick={() => pingHost(p.c.remote_ip!, host())}
        >
          {hostPingText(result())}
        </button>
      </Show>
    );
  };

  const RowCells = (p: { c: Connection }) => {
    const c = () => p.c;
    const hostTip = () => {
      const r = c();
      if (r.remote_ip === null) return "Listening for incoming connections";
      const lines = [r.host, r.remote_ip, r.country && countryName(r.country)];
      return lines.filter(Boolean).join("\n");
    };
    return (
      <tr classList={{ "conn--closed": c().state === "closed" }}>
        <td class="conn__app">
          <Show when={!grouped()} fallback={<PingButton c={c()} />}>
            <div class="conn__who">
              <Avatar app={c().app} name={c().name} />
              {/* The button hangs under the name, so that it takes no width from it. */}
              <span class="conn__label">
                <span class="conn__name" title={nameTip(c())}>{c().name}</span>
                <PingButton c={c()} />
              </span>
            </div>
          </Show>
        </td>
        <td class="conn__cell" title={hostTip()}>
          <Show
            when={c().remote_ip !== null}
            fallback={<div class="conn__host conn__host--listen">— (listening)</div>}
          >
            <div class="conn__host">
              <Show when={c().listed}>
                <span class="conn__listed" title="On the ad and malware list you downloaded">Listed</span>
              </Show>
              {c().host ?? c().remote_ip}
            </div>
            <Show when={c().host !== null || c().country}>
              <div class="conn__ip">
                {[c().host !== null ? c().remote_ip : null, c().country].filter(Boolean).join(" · ")}
              </div>
            </Show>
          </Show>
        </td>
        <td class="conn__port" title={stateLabel(c().state)}>
          {shownPort(c())}
          {/* On a narrow table the Proto and State columns are hidden; they move in here. */}
          {" "}
          <span class="conn__proto-suffix">{proto(c())}</span>
          <span class="conn__state-text">, {stateLabel(c().state)}</span>
        </td>
        <td class="conn__proto">{proto(c())}</td>
        <td class="conn__state">{stateLabel(c().state)}</td>
        <td class="num down">{quiet(c()) ? "—" : formatRate(c().rate.down_bps, rateUnit())}</td>
        <td class="num up">{quiet(c()) ? "—" : formatRate(c().rate.up_bps, rateUnit())}</td>
        <td class="num" title={c().before_start ? "open before Sluice started" : undefined}>
          {formatAge(now() - c().first_seen_ms)}
        </td>
      </tr>
    );
  };

  return (
    <>
      <PingCard inTauri={props.inTauri} />
      <div class="conn-controls">
        <div class="chip-group" role="group" aria-label="Protocol">
          <Chip label="TCP" on={tcp()} onToggle={() => setTcp(!tcp())} />
          <Chip label="UDP" on={udp()} onToggle={() => setUdp(!udp())} />
        </div>
        <div class="chip-group" role="group" aria-label="Where to">
          <Chip label="Internet" on={internet()} onToggle={() => setInternet(!internet())} />
          <Chip label="Local network" on={local()} onToggle={() => setLocal(!local())} />
        </div>
        {/* The switch is last, and Collapse all always takes its room (hidden, not removed),
            so turning grouping on moves nothing at any window width. */}
        <div class="conn-controls__end">
          <button
            type="button"
            class="filter-chip conn__all"
            classList={{ "conn__all--off": !grouped() }}
            onClick={toggleAll}
          >
            {everyAppCollapsed() ? "Expand all" : "Collapse all"}
          </button>
          <button
            type="button"
            class="switch"
            role="switch"
            aria-checked={grouped()}
            onClick={() => setGrouped(!grouped())}
          >
            <span class="switch__track"><span class="switch__thumb" /></span>
            Group by app
          </button>
        </div>
      </div>

      <section class="card">
        <div class="conn-scroll" role="region" aria-label="Connections table" tabindex="0">
          <table class="conn">
            <colgroup>
              <col class="conn-app" />
              <col />
              <col class="conn-port" />
              <col class="conn-proto" />
              <col class="conn-state" />
              <col class="col-num" />
              <col class="col-num" />
              <col class="col-num" />
            </colgroup>
            <thead>
              <tr>
                <For each={COLUMNS}>
                  {(col) => (
                    <th classList={{ num: col.num, [col.cls ?? ""]: !!col.cls }} aria-sort={ariaSort(col.key)}>
                      <button type="button" class="conn__sort" onClick={() => sortBy(col.key, col.first)}>
                        {col.label}
                        <span class="conn__dir" classList={{ "conn__dir--on": sortKey() === col.key }} aria-hidden="true">
                          {sortKey() === col.key && sortDir() === "asc" ? "▲" : "▼"}
                        </span>
                      </button>
                    </th>
                  )}
                </For>
              </tr>
            </thead>
            <tbody
              onPointerOver={(e) => setPointed(!!(e.target as Element).closest("tr:not(.conn__group) > td.conn__app"))}
              onPointerLeave={() => setPointed(false)}
              // Keyboard focus only: a click leaves focus behind, and the list would stay still.
              onFocusIn={(e) => setFocused((e.target as Element).matches(".conn__ping:focus-visible"))}
              onFocusOut={(e) => {
                // Moving between buttons must not re-sort under the one about to be focused.
                if (!(e.relatedTarget as Element | null)?.matches(".conn__ping")) setFocused(false);
              }}
            >
              <For
                each={ids()}
                fallback={
                  <tr class="empty">
                    {/* Spans the six columns that always show; the hidden two keep the cell count at eight. */}
                    <td colSpan={6}>{emptyContent()}</td>
                    <td class="conn__proto" />
                    <td class="conn__state" />
                  </tr>
                }
              >
                {(id) => (id.startsWith("g|") ? <GroupLine id={id} /> : <RowLine id={id} />)}
              </For>
            </tbody>
          </table>
        </div>
        <p class="visually-hidden" role="status">{said()}</p>
        <Show when={omitted() > 0}>
          <p class="conn__foot" role="status">{omitted().toLocaleString("en-US")} more not shown</p>
        </Show>
      </section>
    </>
  );
}
