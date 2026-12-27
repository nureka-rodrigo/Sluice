// What every program is connected to right now, and how good the way out is.
import { invoke } from "@tauri-apps/api/core";
import { createMemo, createSignal, For, onMount, Show } from "solid-js";
import AppIcon from "../AppIcon";
import { createAttention } from "../attention";
import Bed, { BedNote } from "../Bed";
import Choice from "../Choice";
import {
  calmRates,
  connectionsTitle,
  countryIn,
  filterConnections,
  formatAge,
  groupByApp,
  holdOrder,
  keyConnections,
  nameServices,
  nameTip,
  nothingText,
  placeText,
  shownName,
  shownPort,
  sortConnections,
  stateLabel,
  toggleApp,
  visibleRows,
  whereCounts,
  withCountry,
  type AppGroup,
  type Calm,
  type Filter,
  type SortKey,
  type Where,
} from "../connections";
import { folded, followConnections, followServices, grouped, proto, setFolded, setGrouped, setProto, setSorted, setWhere, sorted, where } from "../connectionsStore";
import { alongRows } from "../focus";
import { resting } from "../headline";
import { showTime } from "../historyStore";
import { ChevronIcon, FilterIcon, GlobeIcon, ListeningIcon, LogIcon, NearbyIcon } from "../icons";
import { countryName, isListed } from "../lists";
import { blockList, countryList } from "../listsStore";
import { sumRates } from "../live";
import { connected, snap, status } from "../liveStore";
import Picks from "../Picks";
import { hostPingText, type HostPing } from "../ping";
import PingPane from "../PingPane";
import { go, openApp, query, setQuery } from "../place";
import Rate from "../Rate";
import { createReach } from "../reach";
import { service } from "../serviceStore";
import Split, { Pane, Sign } from "../Split";
import Toggle from "../Toggle";
import type { Connection } from "../types";

type Entry = { id: string; row: Connection; group?: undefined } | { id: string; group: AppGroup; row?: undefined };

const COLUMNS: { key: SortKey; label: string; first: "asc" | "desc" }[] = [
  { key: "app", label: "App", first: "asc" },
  { key: "host", label: "Connected to", first: "asc" },
  { key: "port", label: "Port", first: "asc" },
  { key: "proto", label: "Protocol", first: "asc" },
  { key: "state", label: "State", first: "asc" },
  { key: "down", label: "Down", first: "desc" },
  { key: "up", label: "Up", first: "desc" },
  { key: "open", label: "Open for", first: "desc" },
];
const PLACES: { value: Where; label: string; icon: typeof GlobeIcon }[] = [
  { value: "all", label: "Everywhere", icon: LogIcon },
  { value: "internet", label: "The internet", icon: GlobeIcon },
  { value: "local", label: "The local network", icon: NearbyIcon },
  { value: "listening", label: "Nowhere yet, only listening", icon: ListeningIcon },
];
/** The order stays for this long after the pointer moved over the rows. */
const HOLD_MS = 4_000;
/** Rows are built this many at a time, as the list is scrolled. There can be two thousand. */
const BATCH = 60;

/** One that listens or has closed carries nothing. */
const still = (c: Connection) => c.state === "closed" || c.state === "listening";

export default function Connections() {
  const frame = followConnections();
  onMount(() => {
    void countryList.load();
    void blockList.load();
  });

  // One step for every second that comes, whatever else changes.
  const calm = createMemo<Calm | null>((was) => (frame() === null ? null : calmRates(was, frame()!.rows)), null);
  const all = () => calm()?.rows ?? [];
  const services = followServices(all);
  /** The rows, with what is known of them here: their services, their country, and whether they are on the list. */
  const known = createMemo(() => {
    const rows = withCountry(nameServices(all(), services()), countryList.state().data);
    const bad = blockList.state().data;
    return bad ? rows.map((c) => (c.host !== null && isListed(bad, c.host) ? { ...c, listed: true } : c)) : rows;
  });
  const filter = (): Filter => ({ text: query(), where: where(), proto: proto() });
  const rows = createMemo(() => sortConnections(filterConnections(known(), filter()), sorted().key, sorted().dir));
  const groups = createMemo(() => (grouped() ? groupByApp(rows()) : []));
  const entries = createMemo<Entry[]>(() => {
    const keyed = keyConnections(rows());
    if (!grouped()) return keyed;
    const ids = new Map(keyed.map((k) => [k.row, k.id]));
    return groups().flatMap<Entry>((g) => [
      { id: `g|${g.key}`, group: g },
      ...visibleRows(g, folded()).map((row) => ({ id: ids.get(row)!, row })),
    ]);
  });

  const hands = createAttention<HTMLDivElement>(HOLD_MS);
  // Nothing moves away from under the pointer. What the user asked for is shown at once.
  const order = createMemo<{ shape: string; ids: string[] }>((was) => {
    const next = entries().map((e) => e.id);
    const shape = JSON.stringify([filter(), sorted(), grouped(), [...folded()]]);
    const hold = hands.there() && was?.shape === shape;
    // New ones wait while grouped: at the end they would stand under another app.
    return { shape, ids: hold ? (grouped() ? was.ids : holdOrder(was.ids, next)) : next };
  });
  const byId = createMemo(() => new Map(entries().map((e) => [e.id, e])));
  const { built, onScroll } = createReach(BATCH, ".conns__row");

  // By address, so that a result stays with every row that leads there.
  const [pings, setPings] = createSignal<ReadonlyMap<string, HostPing>>(new Map());
  const [said, setSaid] = createSignal("");
  const pingHost = (ip: string, host: string) => {
    if (pings().get(ip) === "wait") return;
    const keep = (result: HostPing) => setPings((m) => new Map(m).set(ip, result));
    const done = (result: HostPing) => {
      keep(result);
      setSaid(`${host}: ${hostPingText(result)}`);
    };
    keep("wait");
    invoke<number | null>("ping_host", { ip }).then(done, () => done("failed"));
  };

  const title = () => {
    if (status() === null) return "";
    if (!connected()) return resting(service());
    return frame() === null ? "" : connectionsTitle(all());
  };
  const sums = () => sumRates(snap().apps);
  const picked = () => query().trim() !== "" || where() !== "all" || proto() !== "all";
  const counts = createMemo(() => whereCounts(known(), filter()));
  /** The places, and the country that was picked on the map for as long as it is. */
  const places = () => {
    const code = countryIn(where());
    return code === null ? PLACES : [...PLACES, { value: where(), label: countryName(code), icon: GlobeIcon }];
  };
  const allFolded = () => groups().length > 0 && groups().every((g) => folded().has(g.key));

  const sortBy = (key: SortKey, first: "asc" | "desc") =>
    setSorted((was) => (was.key === key ? { key, dir: was.dir === "asc" ? "desc" : "asc" } : { key, dir: first }));

  // Rows keep their elements from second to second. One that has just gone can be read once more before it is removed.
  const Line = (at: { id: string }) => {
    const entry = createMemo<Entry | undefined>((was) => byId().get(at.id) ?? was);
    return at.id.startsWith("g|") ? (
      <Show when={entry()?.group}>{(g) => <Group group={g()} />}</Show>
    ) : (
      <Show when={entry()?.row}>
        {(c) => <Row c={c()} now={frame()?.unix_ms ?? 0} ping={pings().get(c().remote_ip ?? "")} onPing={pingHost} />}
      </Show>
    );
  };

  return (
    <Split
      long
      title={title()}
      onScroll={onScroll}
      under={
        <Show when={connected() && frame() !== null}>
          <Rate bps={sums().down_bps} way="down" />
          <Rate bps={sums().up_bps} way="up" />
        </Show>
      }
      bank={
        <>
          <Pane>
            <Picks
              name="where"
              label="Leading to"
              options={places().map((p) => ({ ...p, count: counts()[p.value] ?? 0 }))}
              value={where()}
              onPick={setWhere}
            />
            <Sign icon={FilterIcon} name="Protocol and groups" says={proto() === "all" ? null : proto().toUpperCase()} />
            <div class="setting">
              <span class="setting__name" aria-hidden="true">Protocol</span>
              <Choice
                name="proto"
                label="Protocol"
                options={[
                  { value: "all", label: "Both" },
                  { value: "tcp", label: "TCP" },
                  { value: "udp", label: "UDP" },
                ]}
                value={proto()}
                onPick={setProto}
              />
            </div>
            <Toggle label="Group by app" checked={grouped()} onChange={setGrouped} />
            <Show when={grouped()}>
              <button type="button" class="link" onClick={() => setFolded(new Set(allFolded() ? [] : groups().map((g) => g.key)))}>
                {allFolded() ? "Expand all" : "Collapse all"}
              </button>
            </Show>
          </Pane>
          <PingPane />
        </>
      }
    >
        <Show when={connected()} fallback={<Bed />}>
          <Show when={frame() !== null}>
            <div
              class="conns"
              classList={{ "conns--grouped": grouped() }}
              role="table"
              aria-label="Connections"
              aria-rowcount={order().ids.length + 1}
            >
              <Heads onSort={sortBy} />
              <div role="rowgroup" onKeyDown={alongRows} {...hands.handlers}>
                <For each={order().ids.slice(0, built())}>{(id) => <Line id={id} />}</For>
              </div>
              <div class="conns__below" style={{ "--rows": Math.max(0, order().ids.length - built()) }} role="none" />
            </div>
            <Show when={rows().length === 0}>
              <BedNote text={nothingText(query(), all().length > 0)}>
                <Show when={picked()}>
                  <button type="button" class="do" onClick={() => (setQuery(""), setWhere("all"), setProto("all"))}>
                    Show all connections
                  </button>
                </Show>
              </BedNote>
            </Show>
            <Show when={frame()!.omitted > 0}>
              <p class="note conns__more">{frame()!.omitted.toLocaleString("en-US")} more are not shown</p>
            </Show>
          </Show>
        </Show>
        <p class="unseen" role="status">{said()}</p>
    </Split>
  );
}

function Heads(props: { onSort: (key: SortKey, first: "asc" | "desc") => void }) {
  const Head = (at: { col: (typeof COLUMNS)[number] }) => {
    const on = () => sorted().key === at.col.key;
    return (
      <span class={`conns__${at.col.key}`} role="columnheader" aria-sort={on() ? (sorted().dir === "asc" ? "ascending" : "descending") : "none"}>
        <button type="button" class="sorter" classList={{ "sorter--on": on(), "sorter--asc": on() && sorted().dir === "asc" }} onClick={() => props.onSort(at.col.key, at.col.first)}>
          {at.col.label}
          <ChevronIcon size={15} />
        </button>
      </span>
    );
  };
  return (
    <div class="conns__heads" role="row">
      <div class="conns__who" role="none">
        <For each={COLUMNS.slice(0, 2)}>{(col) => <Head col={col} />}</For>
      </div>
      <For each={COLUMNS.slice(2)}>{(col) => <Head col={col} />}</For>
    </div>
  );
}

/** The name of a program leads to its page. */
function Program(props: { of: Pick<Connection, "app" | "name" | "services"> }) {
  const name = () => shownName(props.of);
  return (
    <>
      <AppIcon app={props.of.app} name={name()} />
      <button type="button" class="conns__name" title={nameTip(props.of)} onClick={() => openApp(props.of.app, props.of.name)}>
        {name()}
      </button>
    </>
  );
}

function Group(props: { group: AppGroup }) {
  const g = () => props.group;
  const open = () => !folded().has(g().key);
  const word = () => (g().count === 1 ? "connection" : "connections");
  return (
    <div class="conns__group" role="row">
      <div class="conns__whose" role="rowheader">
        {/* It lies under all of the line, so a click anywhere folds the group, except on the name. */}
        <button
          type="button"
          class="conns__fold"
          aria-expanded={open()}
          aria-label={`${shownName(g())}, ${g().count} ${word()}`}
          onClick={() => setFolded(toggleApp(folded(), g().key))}
        >
          <ChevronIcon size={18} />
        </button>
        <Program of={g()} />
        <span class="conns__count" aria-hidden="true">
          {g().count} <span class="conns__word">{word()}</span>
        </span>
      </div>
      <span class="conns__down" role="cell"><Rate bps={g().down} /></span>
      <span class="conns__up" role="cell"><Rate bps={g().up} /></span>
    </div>
  );
}

function Row(props: { c: Connection; now: number; ping: HostPing | undefined; onPing: (ip: string, host: string) => void }) {
  const c = () => props.c;
  const host = () => c().host ?? c().remote_ip;
  /** Said under the port where the columns for it have no room. */
  const how = () => [c().transport.toUpperCase(), c().state === "established" || c().state === "open" ? "" : stateLabel(c().state).toLowerCase()].filter(Boolean).join(", ");
  const showHistory = () => {
    showTime("24h", null, [{ dim: "host", key: host()!, label: host()! }]);
    go("history");
  };
  return (
    <div class="conns__row" classList={{ "conns__row--closed": c().state === "closed" }} role="row">
      <div class="conns__who" role="none">
        <Show when={!grouped()}>
          <span class="conns__app" role="cell">
            <Program of={c()} />
          </span>
        </Show>
        <span class="conns__host" role="cell">
          <Show when={host()} fallback={<span class="conns__quiet">Listening for others to connect</span>}>
            {(h) => (
              <button type="button" class="conns__to" title={[h(), placeText(c()), "Click to see its history"].filter(Boolean).join("\n")} onClick={showHistory}>
                <bdi>{h()}</bdi>
              </button>
            )}
          </Show>
          <Show when={c().listed || placeText(c())}>
            <span class="conns__place">
              <Show when={c().listed}>
                <strong title="On the ad and malware list you downloaded">On your list</strong>
                {placeText(c()) ? ", " : ""}
              </Show>
              {placeText(c())}
            </span>
          </Show>
          <Show when={c().scope === "internet" && c().remote_ip !== null}>
            <button
              type="button"
              class="conns__ping"
              classList={{ "conns__ping--done": props.ping !== undefined }}
              title="Send 3 pings to this address. Many servers do not answer them."
              aria-label={props.ping === undefined ? `Ping ${host()}` : `Ping ${host()}, ${hostPingText(props.ping)}`}
              onClick={() => props.onPing(c().remote_ip!, host()!)}
            >
              {hostPingText(props.ping)}
            </button>
          </Show>
        </span>
      </div>
      <span class="conns__port" role="cell">
        {shownPort(c())}
        <span class="conns__how">{how()}</span>
      </span>
      <span class="conns__proto" role="cell">{c().transport.toUpperCase()}</span>
      <span class="conns__state" role="cell">{stateLabel(c().state)}</span>
      <span class="conns__down" role="cell" classList={{ "conns__none": c().rate.down_bps === 0 }}>
        <Show when={!still(c())}><Rate bps={c().rate.down_bps} /></Show>
      </span>
      <span class="conns__up" role="cell" classList={{ "conns__none": c().rate.up_bps === 0 }}>
        <Show when={!still(c())}><Rate bps={c().rate.up_bps} /></Show>
      </span>
      <span class="conns__open flow" role="cell" title={c().before_start ? "It was open before Sluice started" : undefined}>
        {formatAge(props.now - c().first_seen_ms)}
      </span>
    </div>
  );
}
