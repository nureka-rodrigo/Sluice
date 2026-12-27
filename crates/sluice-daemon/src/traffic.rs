//! Traffic detail for the history: what each app moved to which host, over
//! which kind of traffic, to the internet or the local network.
//!
//! Like the usage buffer, it fills during the tick (no I/O, nothing on the
//! capture path) and is written once, when the minute closes.

use std::collections::HashMap;
use std::net::IpAddr;

use sluice_core::{canonical, is_local_network, traffic_kind, AppId, AppInfo, FlowKey, Pid};
use sluice_store::{Scope, OTHER_HOSTS, UNATTRIBUTED};

use crate::apps::truncate_chars;
use crate::history::Closed;

/// After this many rows in a minute, the quietest are folded into
/// "Other hosts" (one row per app and scope), so a port scan or a torrent
/// cannot make the write unbounded.
pub const MAX_MINUTE_ROWS: usize = 300;

/// Longest host name kept, in characters (a DNS name is at most 253).
const MAX_HOST_CHARS: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    app: AppId,
    host: String,
    kind: &'static str,
    scope: ScopeKey,
}

/// `Scope` without the store's type in a hash key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum ScopeKey {
    Internet,
    Local,
    Unclassified,
}

impl From<ScopeKey> for Scope {
    fn from(s: ScopeKey) -> Self {
        match s {
            ScopeKey::Internet => Scope::Internet,
            ScopeKey::Local => Scope::Local,
            ScopeKey::Unclassified => Scope::Unclassified,
        }
    }
}

/// One stored row of a finished minute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrafficEntry {
    pub app: AppId,
    pub name: String,
    pub host: String,
    /// The last address seen behind the name, for a host on the internet.
    pub ip: Option<IpAddr>,
    pub kind: &'static str,
    pub scope: Scope,
    pub up: u64,
    pub down: u64,
}

/// A finished minute, ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTraffic {
    /// UTC minute number (unix seconds / 60).
    pub minute: i64,
    pub rows: Vec<TrafficEntry>,
}

/// Per-host, per-type bytes of the minute in progress.
#[derive(Default)]
pub struct TrafficBuffer {
    minute: Option<i64>,
    rows: HashMap<Key, (u64, u64)>,
    /// App display names, kept current.
    names: HashMap<AppId, String>,
    /// The last address of each named host on the internet.
    ips: HashMap<String, IpAddr>,
    /// What the flows accounted for, per app: `(up, down)`.
    flow_totals: HashMap<AppId, (u64, u64)>,
}

impl TrafficBuffer {
    /// Move to `minute`. If it is a later minute than the open one, the open
    /// one is closed and returned (when it holds anything). `usage` is the
    /// per-app total of the same minute from the usage buffer: bytes an app
    /// moved that no flow accounted for (a full flow table, an event the
    /// flow table missed) are added as "(not attributed)", so the app's
    /// traffic adds up to its usage.
    pub fn advance(&mut self, minute: i64, usage: Option<&Closed>) -> Option<ClosedTraffic> {
        match self.minute {
            Some(open) if minute <= open => None,
            Some(_) => {
                let closed = self.finish(usage);
                self.minute = Some(minute);
                closed
            }
            None => {
                self.minute = Some(minute);
                None
            }
        }
    }

    /// Add one flow's bytes to the open minute. `host_name(pid, ip)` is the
    /// DNS name an app looked up for the address, if any.
    pub fn record_flow(
        &mut self,
        info: &AppInfo,
        key: &FlowKey,
        up: u64,
        down: u64,
        host_name: impl Fn(Pid, IpAddr) -> Option<String>,
    ) {
        if up == 0 && down == 0 {
            return;
        }
        let ip = canonical(key.remote_ip);
        let name = host_name(key.pid, ip);
        let named = name.is_some();
        let mut host = name.unwrap_or_else(|| ip.to_string());
        truncate_chars(&mut host, MAX_HOST_CHARS);
        let scope = if is_local_network(ip) {
            ScopeKey::Local
        } else {
            ScopeKey::Internet
        };
        if named && scope == ScopeKey::Internet {
            match self.ips.get_mut(&host) {
                Some(last) => *last = ip,
                None => {
                    self.ips.insert(host.clone(), ip);
                }
            }
        }
        let kind = traffic_kind(key.protocol, key.local_port, key.remote_port);
        self.add(info, host, kind, scope, up, down);
        let totals = self.flow_totals.entry(info.app.clone()).or_default();
        totals.0 = totals.0.saturating_add(up);
        totals.1 = totals.1.saturating_add(down);
    }

    fn add(
        &mut self,
        info: &AppInfo,
        host: String,
        kind: &'static str,
        scope: ScopeKey,
        up: u64,
        down: u64,
    ) {
        let key = Key {
            app: info.app.clone(),
            host,
            kind,
            scope,
        };
        let slot = self.rows.entry(key).or_default();
        slot.0 = slot.0.saturating_add(up);
        slot.1 = slot.1.saturating_add(down);
        match self.names.get_mut(&info.app) {
            Some(name) => name.clone_from(&info.name),
            None => {
                self.names.insert(info.app.clone(), info.name.clone());
            }
        }
    }

    /// Close the open minute now (shutdown).
    pub fn take(&mut self, usage: Option<&Closed>) -> Option<ClosedTraffic> {
        self.finish(usage)
    }

    /// The open minute as it would be stored if it closed now. Leaves the
    /// buffer as it is, so a client can read the minute in progress.
    pub fn peek(&self, usage: Option<&Closed>) -> Option<ClosedTraffic> {
        self.snapshot(usage)
    }

    fn finish(&mut self, usage: Option<&Closed>) -> Option<ClosedTraffic> {
        let closed = self.snapshot(usage);
        self.rows.clear();
        self.flow_totals.clear();
        self.names.clear();
        self.ips.clear();
        closed
    }

    fn snapshot(&self, usage: Option<&Closed>) -> Option<ClosedTraffic> {
        let minute = self.minute?;
        let mut rows = self.rows.clone();
        let mut names = self.names.clone();
        if let Some(usage) = usage {
            for a in &usage.apps {
                let (flow_up, flow_down) = self.flow_totals.get(&a.app).copied().unwrap_or((0, 0));
                let (up, down) = (
                    a.up.saturating_sub(flow_up),
                    a.down.saturating_sub(flow_down),
                );
                if up > 0 || down > 0 {
                    let key = Key {
                        app: a.app.clone(),
                        host: UNATTRIBUTED.to_owned(),
                        kind: sluice_core::OTHER_KIND,
                        scope: ScopeKey::Unclassified,
                    };
                    let slot = rows.entry(key).or_default();
                    slot.0 = slot.0.saturating_add(up);
                    slot.1 = slot.1.saturating_add(down);
                    names.entry(a.app.clone()).or_insert_with(|| a.name.clone());
                }
            }
        }
        if rows.is_empty() {
            return None;
        }

        let mut rows: Vec<(Key, (u64, u64))> = rows.into_iter().collect();
        // Busiest first; the key breaks ties so the cut is deterministic.
        rows.sort_by(|a, b| {
            let total = |r: &(Key, (u64, u64))| r.1 .0.saturating_add(r.1 .1);
            total(b)
                .cmp(&total(a))
                .then_with(|| a.0.app.cmp(&b.0.app))
                .then_with(|| a.0.host.cmp(&b.0.host))
                .then_with(|| a.0.kind.cmp(b.0.kind))
        });

        let entry = |key: Key, up: u64, down: u64| {
            let name = names
                .get(&key.app)
                .cloned()
                .unwrap_or_else(|| key.app.0.clone());
            TrafficEntry {
                app: key.app,
                name,
                ip: self.ips.get(&key.host).copied(),
                host: key.host,
                kind: key.kind,
                scope: key.scope.into(),
                up,
                down,
            }
        };
        let mut out: Vec<TrafficEntry> = Vec::with_capacity(rows.len().min(MAX_MINUTE_ROWS));
        let mut folded: HashMap<(AppId, ScopeKey), (u64, u64)> = HashMap::new();
        for (i, (key, (up, down))) in rows.into_iter().enumerate() {
            if i < MAX_MINUTE_ROWS {
                out.push(entry(key, up, down));
            } else {
                let slot = folded.entry((key.app, key.scope)).or_default();
                slot.0 = slot.0.saturating_add(up);
                slot.1 = slot.1.saturating_add(down);
            }
        }
        let mut folded: Vec<_> = folded.into_iter().collect();
        folded.sort_by(|a, b| a.0.cmp(&b.0));
        for ((app, scope), (up, down)) in folded {
            let key = Key {
                app,
                host: OTHER_HOSTS.to_owned(),
                kind: sluice_core::OTHER_KIND,
                scope,
            };
            out.push(entry(key, up, down));
        }
        Some(ClosedTraffic { minute, rows: out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::AppBytes;
    use sluice_core::Protocol;

    fn info(path: &str, name: &str) -> AppInfo {
        AppInfo {
            app: AppId(path.to_owned()),
            name: name.to_owned(),
        }
    }

    fn flow(pid: Pid, remote: &str, remote_port: u16) -> FlowKey {
        FlowKey {
            pid,
            protocol: Protocol::Tcp,
            local_port: 50_000,
            remote_ip: remote.parse().unwrap(),
            remote_port,
        }
    }

    fn no_names(_: Pid, _: IpAddr) -> Option<String> {
        None
    }

    fn usage(apps: &[(&str, u64, u64)]) -> Closed {
        Closed {
            minute: 10,
            apps: apps
                .iter()
                .map(|(p, up, down)| AppBytes {
                    app: AppId((*p).to_owned()),
                    name: (*p).to_owned(),
                    up: *up,
                    down: *down,
                })
                .collect(),
        }
    }

    fn sorted(mut c: ClosedTraffic) -> ClosedTraffic {
        c.rows
            .sort_by(|a, b| (&a.app, &a.host, a.kind).cmp(&(&b.app, &b.host, b.kind)));
        c
    }

    fn total(c: &ClosedTraffic) -> u64 {
        c.rows.iter().map(|r| r.up + r.down).sum()
    }

    #[test]
    fn flows_are_grouped_by_app_host_kind_and_scope() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        let steam = info("steam.exe", "Steam");
        let names = |_: Pid, ip: IpAddr| {
            (ip.to_string() == "203.0.113.9").then(|| "cdn.steam.com".to_owned())
        };

        buf.record_flow(&steam, &flow(1, "203.0.113.9", 443), 10, 1_000, names);
        buf.record_flow(&steam, &flow(1, "203.0.113.9", 443), 1, 100, names);
        buf.record_flow(&steam, &flow(1, "192.168.1.5", 445), 0, 50, names);
        buf.record_flow(&steam, &flow(1, "8.8.8.8", 53), 0, 0, names); // idle: skipped

        let closed = sorted(buf.advance(11, None).unwrap());

        assert_eq!(closed.minute, 10);
        assert_eq!(closed.rows.len(), 2);
        let lan = &closed.rows[0];
        assert_eq!(
            (lan.host.as_str(), lan.kind, lan.scope),
            ("192.168.1.5", "SMB", Scope::Local)
        );
        assert_eq!(lan.down, 50);
        let cdn = &closed.rows[1];
        assert_eq!(
            (cdn.host.as_str(), cdn.kind, cdn.scope, cdn.name.as_str()),
            ("cdn.steam.com", "HTTPS", Scope::Internet, "Steam")
        );
        assert_eq!((cdn.up, cdn.down), (11, 1_100));
    }

    #[test]
    fn a_named_internet_host_keeps_its_last_address() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        let cdn = |_: Pid, _: IpAddr| Some("cdn.example.com".to_owned());
        let a = info("a.exe", "A");
        buf.record_flow(&a, &flow(1, "203.0.113.9", 443), 1, 1, cdn);
        // Another app, another kind of traffic, and written as IPv6.
        let b = info("b.exe", "B");
        buf.record_flow(&b, &flow(2, "::ffff:203.0.113.10", 80), 1, 1, cdn);

        let closed = buf.advance(11, None).unwrap();

        // It is the host's address, whichever app used it.
        let last: IpAddr = "203.0.113.10".parse().unwrap();
        assert_eq!(closed.rows.len(), 2);
        assert!(closed.rows.iter().all(|r| r.ip == Some(last)));

        // The next minute begins without it.
        buf.record_flow(&a, &flow(1, "192.168.1.5", 445), 1, 1, cdn);
        assert_eq!(buf.take(None).unwrap().rows[0].ip, None);
    }

    #[test]
    fn local_and_unnamed_hosts_keep_no_address() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        let a = info("a.exe", "A");
        let nas = |_: Pid, _: IpAddr| Some("nas.local".to_owned());
        buf.record_flow(&a, &flow(1, "192.168.1.5", 445), 1, 1, nas);
        buf.record_flow(&a, &flow(1, "8.8.8.8", 443), 1, 1, no_names);

        let closed = buf.take(Some(&usage(&[("a.exe", 9, 9)]))).unwrap();

        assert_eq!(closed.rows.len(), 3); // with one that is not attributed
        assert!(closed.rows.iter().all(|r| r.ip.is_none()));
    }

    #[test]
    fn ipv4_mapped_addresses_are_listed_as_ipv4() {
        let mut buf = TrafficBuffer::default();
        buf.advance(1, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "::ffff:192.168.0.7", 80),
            1,
            1,
            no_names,
        );

        let closed = buf.advance(2, None).unwrap();

        assert_eq!(closed.rows[0].host, "192.168.0.7");
        assert_eq!(closed.rows[0].scope, Scope::Local);
    }

    #[test]
    fn bytes_no_flow_accounted_for_are_not_attributed() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            5,
            100,
            no_names,
        );

        // The app moved 7 up and 300 down; the flows saw 5 and 100. A second
        // app had no flow at all.
        let closed = sorted(
            buf.advance(11, Some(&usage(&[("a.exe", 7, 300), ("b.exe", 0, 9)])))
                .unwrap(),
        );

        assert_eq!(total(&closed), 5 + 100 + 2 + 200 + 9);
        let a = closed
            .rows
            .iter()
            .find(|r| r.host == UNATTRIBUTED && r.app.0 == "a.exe")
            .unwrap();
        assert_eq!(
            (a.up, a.down, a.scope, a.kind),
            (2, 200, Scope::Unclassified, "Other")
        );
        let b = closed.rows.iter().find(|r| r.app.0 == "b.exe").unwrap();
        assert_eq!((b.up, b.down, b.host.as_str()), (0, 9, UNATTRIBUTED));
    }

    #[test]
    fn flows_that_outrun_the_usage_total_are_not_negative() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            0,
            100,
            no_names,
        );

        // The flow drain saw a few bytes the usage drain had not yet.
        let closed = buf.advance(11, Some(&usage(&[("a.exe", 0, 90)]))).unwrap();

        assert_eq!(closed.rows.len(), 1);
        assert_eq!(total(&closed), 100);
    }

    #[test]
    fn a_flood_of_hosts_folds_into_other_hosts() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        let a = info("a.exe", "A");
        let b = info("b.exe", "B");
        let n = MAX_MINUTE_ROWS + 50;
        let mut expected = 0;
        for i in 0..n {
            let ip = format!("203.0.{}.{}", i / 250, i % 250 + 1);
            let owner = if i % 2 == 0 { &a } else { &b };
            let bytes = 1_000 + i as u64;
            expected += bytes;
            buf.record_flow(owner, &flow(1, &ip, 443), 0, bytes, no_names);
        }

        let closed = buf.advance(11, None).unwrap();

        // Nothing lost; the cut rows became per-app "Other hosts" rows.
        assert_eq!(total(&closed), expected);
        let others: Vec<_> = closed
            .rows
            .iter()
            .filter(|r| r.host == OTHER_HOSTS)
            .collect();
        assert_eq!(others.len(), 2);
        assert!(closed.rows.len() <= MAX_MINUTE_ROWS + 2);
        // The busiest hosts kept their own rows.
        assert!(closed
            .rows
            .iter()
            .any(|r| r.down == 1_000 + n as u64 - 1 && r.host != OTHER_HOSTS));
    }

    #[test]
    fn a_quiet_minute_closes_to_nothing_and_names_do_not_leak() {
        let mut buf = TrafficBuffer::default();
        buf.advance(1, None);
        assert_eq!(buf.advance(2, None), None);
        buf.record_flow(
            &info("a.exe", "Old"),
            &flow(1, "8.8.8.8", 443),
            1,
            1,
            no_names,
        );
        assert_eq!(buf.advance(3, None).unwrap().rows[0].name, "Old");
        buf.record_flow(
            &info("a.exe", "New"),
            &flow(1, "8.8.8.8", 443),
            1,
            1,
            no_names,
        );
        assert_eq!(buf.take(None).unwrap().rows[0].name, "New");
    }

    #[test]
    fn peeking_shows_the_open_minute_without_closing_it() {
        let mut buf = TrafficBuffer::default();
        buf.advance(10, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            1,
            100,
            no_names,
        );
        let usage = usage(&[("a.exe", 1, 130)]);

        let peeked = buf.peek(Some(&usage)).unwrap();

        assert_eq!(peeked.minute, 10);
        assert_eq!(total(&peeked), 1 + 130); // 100 by flow, 30 not attributed
                                             // Nothing was taken: the same again, and more can be added.
        assert_eq!(buf.peek(Some(&usage)), Some(peeked));
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            0,
            5,
            no_names,
        );
        let closed = buf.advance(11, None).unwrap();
        assert_eq!(total(&closed), 1 + 105);
    }

    #[test]
    fn a_clock_that_steps_back_keeps_the_open_minute() {
        let mut buf = TrafficBuffer::default();
        buf.advance(50, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            1,
            1,
            no_names,
        );
        assert_eq!(buf.advance(40, None), None);
        assert_eq!(buf.take(None).unwrap().minute, 50);
    }

    #[test]
    fn long_host_names_are_cut() {
        let mut buf = TrafficBuffer::default();
        buf.advance(1, None);
        buf.record_flow(
            &info("a.exe", "A"),
            &flow(1, "8.8.8.8", 443),
            1,
            1,
            |_, _| Some("x".repeat(1_000)),
        );
        let closed = buf.take(None).unwrap();
        assert_eq!(closed.rows[0].host.chars().count(), MAX_HOST_CHARS);
    }
}
