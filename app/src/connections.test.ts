import { test } from "node:test";
import assert from "node:assert/strict";
import {
  connectionKey,
  emptyMessage,
  filterConnections,
  formatAge,
  groupByApp,
  holdOrder,
  nameServices,
  nameTip,
  keyConnections,
  sortConnections,
  stateLabel,
  toggleApp,
  visibleRows,
} from "./connections.ts";
import { demoConnections } from "./demo.ts";
import type { ConnState, Connection } from "./types.ts";

const ALL = { text: "", tcp: true, udp: true, internet: true, local: true };

function conn(over: Partial<Connection> = {}): Connection {
  return {
    app: "c:\\apps\\a.exe",
    name: "A",
    pid: 10,
    transport: "tcp",
    state: "established",
    local_port: 50000,
    remote_ip: "203.0.113.1",
    remote_port: 443,
    host: null,
    scope: "internet",
    rate: { up_bps: 0, down_bps: 0 },
    first_seen_ms: 0,
    before_start: false,
    ...over,
  };
}

const rate = (down_bps: number, up_bps = 0) => ({ up_bps, down_bps });
const names = (rows: Connection[]) => rows.map((r) => r.name);

test("sort_by_down_desc_default", () => {
  const rows = [
    conn({ name: "low", rate: rate(10) }),
    conn({ name: "high", rate: rate(900) }),
    conn({ name: "mid", rate: rate(500) }),
  ];
  assert.deepEqual(names(sortConnections(rows, "down", "desc")), ["high", "mid", "low"]);
  assert.deepEqual(names(sortConnections(rows, "down", "asc")), ["low", "mid", "high"]);
  assert.deepEqual(names(rows), ["low", "high", "mid"], "the input is not reordered");
});

test("sort_ties_fall_back_to_up_then_name", () => {
  const rows = [
    conn({ name: "b", rate: rate(5, 1) }),
    conn({ name: "c", rate: rate(5, 9) }),
    conn({ name: "a", rate: rate(5, 1) }),
  ];
  assert.deepEqual(names(sortConnections(rows, "down", "desc")), ["c", "a", "b"]);
});

test("sort_by_host_uses_name_then_ip", () => {
  const rows = [
    conn({ name: "ip-9", host: null, remote_ip: "9.9.9.9" }),
    conn({ name: "host-m", host: "m.example.com", remote_ip: "1.1.1.1" }),
    conn({ name: "host-a", host: "a.example.com", remote_ip: "8.8.8.8" }),
    conn({ name: "ip-198", host: null, remote_ip: "198.51.100.2" }),
  ];
  // "198..." < "9.9.9.9" < "a." < "m." as text, ignoring case.
  assert.deepEqual(names(sortConnections(rows, "host", "asc")), ["ip-198", "ip-9", "host-a", "host-m"]);
  assert.deepEqual(names(sortConnections(rows, "host", "desc")), ["host-m", "host-a", "ip-9", "ip-198"]);
});

test("sort_listeners_go_last_either_way", () => {
  const rows = [
    conn({ name: "listen", state: "listening", remote_ip: null, remote_port: null, scope: null, local_port: 1 }),
    conn({ name: "x", host: "x.example.com", remote_port: 80 }),
    conn({ name: "y", host: "y.example.com", remote_port: 443 }),
  ];
  assert.equal(sortConnections(rows, "host", "asc").at(-1)!.name, "listen");
  assert.equal(sortConnections(rows, "host", "desc").at(-1)!.name, "listen");
});

test("sort_by_port_uses_the_local_port_of_a_listener", () => {
  const rows = [
    conn({ name: "https", remote_port: 443 }),
    conn({ name: "listen", state: "listening", remote_ip: null, remote_port: null, scope: null, local_port: 50000 }),
    conn({ name: "dns", transport: "udp", remote_port: 53 }),
  ];
  assert.deepEqual(names(sortConnections(rows, "port", "asc")), ["dns", "https", "listen"]);
});

test("sort_by_open_desc_is_longest_open_first", () => {
  const rows = [
    conn({ name: "new", first_seen_ms: 9_000 }),
    conn({ name: "old", first_seen_ms: 1_000 }),
  ];
  assert.deepEqual(names(sortConnections(rows, "open", "desc")), ["old", "new"]);
  assert.deepEqual(names(sortConnections(rows, "open", "asc")), ["new", "old"]);
});

test("sort_by_proto_state_and_app", () => {
  const rows = [
    conn({ name: "Zed", transport: "udp", state: "open" }),
    conn({ name: "alpha", transport: "tcp", state: "established" }),
    conn({ name: "Mid", transport: "tcp", state: "closed" }),
  ];
  assert.deepEqual(names(sortConnections(rows, "app", "asc")), ["alpha", "Mid", "Zed"]);
  assert.deepEqual(names(sortConnections(rows, "proto", "desc")).slice(0, 1), ["Zed"]);
  assert.deepEqual(names(sortConnections(rows, "state", "asc")), ["Mid", "alpha", "Zed"]);
});

test("filter_text_matches_app_host_or_ip", () => {
  const rows = [
    conn({ name: "Steam", app: "c:\\steam\\steam.exe", host: "cdn.example.com", remote_ip: "203.0.113.40" }),
    conn({ name: "Chrome", host: "safebrowsing.googleapis.com", remote_ip: "198.51.100.5" }),
    conn({ name: "Valorant", host: null, remote_ip: "192.0.2.7" }),
  ];
  const hit = (text: string) => names(filterConnections(rows, { ...ALL, text }));
  assert.deepEqual(hit("steam"), ["Steam"]);
  assert.deepEqual(hit("STEAM"), ["Steam"]);
  assert.deepEqual(hit("googleapis"), ["Chrome"]);
  assert.deepEqual(hit("GoogleAPIs"), ["Chrome"]);
  assert.deepEqual(hit("192.0.2"), ["Valorant"]);
  assert.deepEqual(hit("  192.0.2  "), ["Valorant"], "surrounding spaces are ignored");
  assert.equal(hit("").length, 3);
  assert.equal(hit("nothing like this").length, 0);
});

test("filter_chips", () => {
  const rows = [
    conn({ name: "tcp-net", transport: "tcp", scope: "internet" }),
    conn({ name: "udp-lan", transport: "udp", state: "open", scope: "local", remote_ip: "192.168.1.9" }),
    conn({ name: "tcp-lan", transport: "tcp", scope: "local", remote_ip: "10.0.0.2" }),
    conn({ name: "listen", transport: "tcp", state: "listening", remote_ip: null, remote_port: null, scope: null }),
  ];
  const show = (q: Partial<typeof ALL>) => names(filterConnections(rows, { ...ALL, ...q }));
  assert.deepEqual(show({ tcp: false }), ["udp-lan"]);
  assert.deepEqual(show({ udp: false }), ["tcp-net", "tcp-lan", "listen"]);
  assert.deepEqual(show({ internet: false }), ["udp-lan", "tcp-lan", "listen"]);
  assert.deepEqual(show({ local: false }), ["tcp-net", "listen"]);
  assert.deepEqual(show({ internet: false, local: false }), ["listen"], "listeners have no scope and stay");
  assert.deepEqual(show({ tcp: false, udp: false }), []);
});

test("filter_returns_the_input_when_nothing_is_filtered", () => {
  const rows = [conn()];
  assert.equal(filterConnections(rows, ALL), rows);
});

test("group_sums_counts_and_rates", () => {
  const rows = [
    conn({ app: "a", name: "A", rate: rate(100, 10) }),
    conn({ app: "b", name: "B", rate: rate(5, 1) }),
    conn({ app: "a", name: "A", rate: rate(50, 5), state: "closed" }),
    conn({ app: "a", name: "A", rate: rate(1, 1) }),
  ];
  const groups = groupByApp(rows);
  assert.equal(groups.length, 2);
  assert.deepEqual(
    groups.map((g) => [g.app, g.name, g.count, g.down, g.up, g.rows.length]),
    [
      ["a", "A", 3, 151, 16, 3],
      ["b", "B", 1, 5, 1, 1],
    ],
  );
  assert.deepEqual(groups[0].rows, [rows[0], rows[2], rows[3]], "rows keep their order inside a group");
  assert.deepEqual(groupByApp([]), []);
});

test("collapsing_an_app_hides_only_its_rows", () => {
  const rows = [conn({ app: "a", name: "A" }), conn({ app: "a", name: "A", pid: 11 }), conn({ app: "b", name: "B" })];
  const [a, b] = groupByApp(rows);
  assert.deepEqual(visibleRows(a, new Set()), a.rows, "open: every row shows");
  assert.deepEqual(visibleRows(a, new Set(["a"])), [], "collapsed: none show");
  assert.deepEqual(visibleRows(b, new Set(["a"])), b.rows, "another app's collapse does not touch this one");
  assert.equal(a.count, 2, "the header still counts the hidden rows");
});

test("toggle_app_flips_membership_without_mutating", () => {
  const empty: ReadonlySet<string> = new Set();
  const one = toggleApp(empty, "a");
  assert.deepEqual([...one], ["a"]);
  assert.equal(empty.size, 0, "the input set is left alone");
  assert.deepEqual([...toggleApp(one, "a")], []);
  assert.deepEqual([...toggleApp(one, "b")].sort(), ["a", "b"]);
});

test("format_age_vectors", () => {
  assert.equal(formatAge(0), "0s");
  assert.equal(formatAge(999), "0s");
  assert.equal(formatAge(59_000), "59s");
  assert.equal(formatAge(61_000), "1m");
  assert.equal(formatAge(3_840_000), "1h 4m");
  assert.equal(formatAge(3_600_000), "1h 0m");
  assert.equal(formatAge(183_600_000), "2d 3h");
  assert.equal(formatAge(-5_000), "0s", "a clock step back never shows a negative age");
});

test("state_labels", () => {
  const states: ConnState[] = [
    "established", "syn_sent", "syn_received", "fin_wait1", "fin_wait2",
    "close_wait", "closing", "last_ack", "listening", "open", "closed",
  ];
  const labels = states.map(stateLabel);
  assert.equal(new Set(labels).size, states.length, "every state has its own label");
  assert.equal(stateLabel("established"), "Established");
  assert.equal(stateLabel("listening"), "Listening");
  assert.equal(stateLabel("open"), "Open");
  assert.equal(stateLabel("closing"), "Closing");
  for (const l of labels) assert.match(l, /^[A-Z]/);
});

test("keys_are_stable_and_unique", () => {
  const a = conn({ pid: 1, local_port: 5, remote_ip: "1.2.3.4", remote_port: 80 });
  assert.equal(connectionKey(a), connectionKey({ ...a, rate: rate(99), host: "x.test", state: "closed" }));
  assert.notEqual(connectionKey(a), connectionKey({ ...a, pid: 2 }));
  assert.notEqual(connectionKey(a), connectionKey({ ...a, transport: "udp" }));
  assert.notEqual(connectionKey(a), connectionKey({ ...a, remote_port: 81 }));
  // Two listeners on one port (IPv4 and IPv6) look the same; they still get distinct keys.
  const l = conn({ state: "listening", remote_ip: null, remote_port: null, scope: null });
  const keyed = keyConnections([l, { ...l }, a]);
  assert.equal(new Set(keyed.map((k) => k.id)).size, 3);
  assert.equal(keyed[0].id, connectionKey(l), "the first of a pair keeps the plain key");
  assert.deepEqual(keyed.map((k) => k.row), [l, { ...l }, a]);
});

test("demo_frame_is_plausible", () => {
  const f = demoConnections(1_800_000_000_000);
  assert.ok(f.rows.length >= 20 && f.rows.length <= 30, `${f.rows.length} rows`);
  assert.equal(f.unix_ms, 1_800_000_000_000);
  const has = (p: (c: Connection) => boolean) => f.rows.some(p);
  assert.ok(has((c) => c.state === "listening" && c.remote_ip === null && c.scope === null));
  assert.ok(has((c) => c.state === "closed"));
  assert.ok(has((c) => c.scope === "internet") && has((c) => c.scope === "local"));
  assert.ok(has((c) => c.transport === "udp") && has((c) => c.transport === "tcp"));
  assert.ok(has((c) => c.host !== null) && has((c) => c.host === null && c.remote_ip !== null));
  assert.ok(has((c) => c.before_start));
  assert.equal(new Set(keyConnections(f.rows).map((k) => k.id)).size, f.rows.length);
  for (const c of f.rows) {
    assert.ok(c.first_seen_ms <= f.unix_ms);
    if (c.state === "closed" || c.state === "listening") assert.deepEqual(c.rate, rate(0));
  }
});

test("emptyMessage puts a stopped service before the search", () => {
  const stopped = "Connections show here once the Sluice service is running.";
  assert.equal(emptyMessage(false, "", false), stopped);
  assert.equal(emptyMessage(false, "chrome", false), stopped);
  assert.equal(emptyMessage(false, "  chrome ", true), stopped);
});

test("emptyMessage when the service is running", () => {
  assert.equal(emptyMessage(true, " chrome ", false), "No connections match \u201cchrome\u201d");
  assert.equal(emptyMessage(true, "", true), "No connections match these filters.");
  assert.equal(emptyMessage(true, "", false), "No open connections.");
});

test("a held order keeps every row where it is", () => {
  assert.deepEqual(holdOrder(["a", "b", "c"], ["c", "d", "a"]), ["a", "b", "c", "d"]);
  assert.deepEqual(holdOrder([], ["a"]), ["a"]);
});

test("svchost rows are named by their services and grouped by process", () => {
  const svchost = "c:\\windows\\system32\\svchost.exe";
  const rows = [
    conn({ app: svchost, name: "svchost", pid: 4 }),
    conn({ app: svchost, name: "svchost", pid: 5 }),
    conn({ app: svchost, name: "svchost", pid: 6 }),
    conn({ app: "a", name: "A", pid: 4 }),
  ];
  const named = nameServices(rows, new Map([[4, ["Windows Update"]], [5, ["DCOM", "Plug and Play", "Power"]]]));
  assert.deepEqual(named.map((c) => c.name), ["Windows Update", "DCOM and 2 more", "svchost", "A"]);
  assert.equal(nameTip(named[1]), `DCOM\nPlug and Play\nPower\n${svchost}`);
  assert.equal(filterConnections(named, { text: "plug and", tcp: true, udp: true, internet: true, local: true }).length, 1);
  // The same groups before the names arrive as after, so none moves or unfolds.
  assert.deepEqual(groupByApp(named).map((g) => g.key), groupByApp(rows).map((g) => g.key));
  assert.equal(new Set(groupByApp(named).map((g) => g.key)).size, 4);
});

test("the search finds a country by name", () => {
  const rows = [conn({ remote_ip: "1.0.4.1", country: "AU" }), conn({ remote_ip: "8.8.8.8" })];
  const found = filterConnections(rows, { text: "austral", tcp: true, udp: true, internet: true, local: true });
  assert.deepEqual(found, [rows[0]]);
});
