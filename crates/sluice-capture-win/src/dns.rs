//! Host names from `Microsoft-Windows-DNS-Client` query-completed events.
//!
//! The ETW callback hands each answer to a [`NameCache`], which maps the
//! answered addresses to the queried name per process. Nothing here touches
//! the OS, so it is all testable with a fake clock.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::time::{Duration, Instant};

use sluice_core::{canonical, Pid};

/// Most (pid, address) entries kept; the oldest is dropped beyond this.
pub const NAME_CAPACITY: usize = 4_096;
/// How long a name is kept when its address has no live flow.
pub const NAME_TTL: Duration = Duration::from_secs(24 * 3600);
/// Longest host name kept, in bytes (the DNS limit).
const MAX_NAME_LEN: usize = 253;

/// Parses a DNS-Client `QueryResults` string into `out`.
///
/// Entries are separated by `;`. Each is an address (`93.184.216.34`,
/// `2606:2800:220:1::248`) or a record of another type (`type:  5 edge.example.net`),
/// which is skipped, as is anything else that is not an address. IPv4-mapped
/// IPv6 addresses become plain IPv4.
pub fn parse_results(s: &str, out: &mut Vec<IpAddr>) {
    for entry in s.split(';') {
        if let Ok(ip) = entry.trim().parse::<IpAddr>() {
            out.push(canonical(ip));
        }
    }
}

#[derive(Debug)]
struct Entry {
    name: String,
    at: Instant,
}

/// IP to host name, from what each process looked up.
#[derive(Debug, Default)]
pub struct NameCache {
    by_pid_ip: HashMap<(Pid, IpAddr), Entry>,
    /// The process that most recently resolved each address, for lookups by
    /// a process that did not resolve it itself.
    latest: HashMap<IpAddr, Pid>,
}

impl NameCache {
    /// Records that `pid` looked up `name` and was answered with `ips`.
    /// Addresses are made canonical. The oldest entries go when the cache is full.
    pub fn insert(&mut self, pid: Pid, name: &str, ips: &[IpAddr], now: Instant) {
        let name = name.trim().trim_end_matches('.');
        if name.is_empty() || name.len() > MAX_NAME_LEN {
            return;
        }
        for &ip in ips {
            let ip = canonical(ip);
            if !self.by_pid_ip.contains_key(&(pid, ip)) && self.by_pid_ip.len() >= NAME_CAPACITY {
                self.evict_oldest();
            }
            let entry = Entry {
                name: name.to_owned(),
                at: now,
            };
            self.by_pid_ip.insert((pid, ip), entry);
            self.latest.insert(ip, pid);
        }
    }

    /// The name `pid` looked up for `ip`, else the one most recently looked up by any process.
    pub fn get(&self, pid: Pid, ip: IpAddr) -> Option<&str> {
        let ip = canonical(ip);
        let entry = self.by_pid_ip.get(&(pid, ip)).or_else(|| {
            let latest = self.latest.get(&ip)?;
            self.by_pid_ip.get(&(*latest, ip))
        })?;
        Some(&entry.name)
    }

    /// Drops names older than [`NAME_TTL`], except for addresses in `live`.
    pub fn expire(&mut self, now: Instant, live: &HashSet<IpAddr>) {
        let expired: Vec<(Pid, IpAddr)> = self
            .by_pid_ip
            .iter()
            .filter(|((_, ip), e)| {
                now.saturating_duration_since(e.at) >= NAME_TTL && !live.contains(ip)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in expired {
            self.remove(key);
        }
    }

    /// Number of (pid, address) entries.
    pub fn len(&self) -> usize {
        self.by_pid_ip.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_pid_ip.is_empty()
    }

    /// Records the answers of one completed query, given the raw
    /// `QueryResults` string. Returns the number of addresses recorded.
    pub fn record_answer(&mut self, pid: Pid, name: &str, results: &str, now: Instant) -> usize {
        let mut ips = Vec::new();
        parse_results(results, &mut ips);
        self.insert(pid, name, &ips, now);
        ips.len()
    }

    /// A linear scan: it only runs when the cache is full and a new entry
    /// arrives, and DNS answers are rare.
    fn evict_oldest(&mut self) {
        let oldest = self
            .by_pid_ip
            .iter()
            .min_by_key(|(_, e)| e.at)
            .map(|(key, _)| *key);
        if let Some(key) = oldest {
            self.remove(key);
        }
    }

    fn remove(&mut self, key: (Pid, IpAddr)) {
        self.by_pid_ip.remove(&key);
        if self.latest.get(&key.1) == Some(&key.0) {
            self.latest.remove(&key.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn parse_results_cname_v6_mapped() {
        let mut out = Vec::new();
        parse_results(
            "type:  5 edge.example.net;::ffff:93.184.216.34;2606:2800:220:1::248;",
            &mut out,
        );
        assert_eq!(out, [ip("93.184.216.34"), ip("2606:2800:220:1::248")]);
    }

    #[test]
    fn parse_results_ignores_garbage() {
        let mut out = Vec::new();
        parse_results("", &mut out);
        parse_results(";;  ;", &mut out);
        parse_results("not an ip;type:  5 a.b;999.1.1.1;fe80::1%5;1.2.3", &mut out);
        assert!(out.is_empty());
        parse_results(" 1.2.3.4 ;; 5.6.7.8", &mut out);
        assert_eq!(out, [ip("1.2.3.4"), ip("5.6.7.8")]);
    }

    #[test]
    fn cache_prefers_pid_then_any() {
        let x = ip("93.184.216.34");
        let t = Instant::now();
        let mut cache = NameCache::default();
        cache.insert(10, "a.com", &[x], t);
        cache.insert(20, "b.com", &[x], t + Duration::from_secs(1));
        assert_eq!(cache.get(10, x), Some("a.com"));
        assert_eq!(cache.get(20, x), Some("b.com"));
        assert_eq!(cache.get(30, x), Some("b.com"));
        assert_eq!(cache.get(30, ip("1.1.1.1")), None);
        // A v4-mapped lookup finds the plain IPv4 entry.
        assert_eq!(cache.get(10, ip("::ffff:93.184.216.34")), Some("a.com"));
        // The latest lookup by anyone wins for the fallback.
        cache.insert(10, "c.com", &[x], t + Duration::from_secs(2));
        assert_eq!(cache.get(30, x), Some("c.com"));
    }

    #[test]
    fn cache_expires_after_ttl_unless_live() {
        let (a, b) = (ip("1.1.1.1"), ip("2.2.2.2"));
        let t = Instant::now();
        let mut cache = NameCache::default();
        cache.insert(1, "a.com", &[a], t);
        cache.insert(1, "b.com", &[b], t);
        let live: HashSet<IpAddr> = [a].into();

        cache.expire(t + NAME_TTL - Duration::from_secs(1), &HashSet::new());
        assert_eq!(cache.len(), 2);

        cache.expire(t + NAME_TTL, &live);
        assert_eq!(cache.get(1, a), Some("a.com"));
        assert_eq!(cache.get(1, b), None);

        cache.expire(t + NAME_TTL, &HashSet::new());
        assert!(cache.is_empty());
        assert_eq!(cache.get(2, a), None);
    }

    #[test]
    fn cache_capacity_evicts_oldest() {
        let t = Instant::now();
        let mut cache = NameCache::default();
        let addr = |i: usize| IpAddr::from([10, 1, (i >> 8) as u8, i as u8]);
        for i in 0..NAME_CAPACITY {
            let at = t + Duration::from_millis(i as u64);
            cache.insert(1, "old.com", &[addr(i)], at);
        }
        assert_eq!(cache.len(), NAME_CAPACITY);
        cache.insert(2, "new.com", &[ip("8.8.8.8")], t + Duration::from_secs(60));
        assert_eq!(cache.len(), NAME_CAPACITY);
        assert_eq!(cache.get(2, ip("8.8.8.8")), Some("new.com"));
        assert_eq!(cache.get(1, addr(0)), None);
        assert_eq!(cache.get(9, addr(0)), None);
        assert_eq!(cache.get(1, addr(1)), Some("old.com"));
        // Re-answering an address already held does not evict.
        cache.insert(1, "again.com", &[addr(1)], t + Duration::from_secs(61));
        assert_eq!(cache.len(), NAME_CAPACITY);
        assert_eq!(cache.get(1, addr(2)), Some("old.com"));
    }

    #[test]
    fn insert_ignores_empty_and_overlong_names() {
        let x = ip("1.2.3.4");
        let mut cache = NameCache::default();
        cache.insert(1, "  ", &[x], Instant::now());
        cache.insert(1, &"a".repeat(300), &[x], Instant::now());
        assert!(cache.is_empty());
        cache.insert(1, "example.com.", &[x], Instant::now());
        assert_eq!(cache.get(1, x), Some("example.com"));
    }

    #[test]
    fn record_answer_maps_every_address_to_the_name() {
        let mut cache = NameCache::default();
        let n = cache.record_answer(
            7,
            "www.example.com",
            "type:  5 edge.example.net;::ffff:93.184.216.34;2606:2800:220:1::248;",
            Instant::now(),
        );
        assert_eq!(n, 2);
        assert_eq!(cache.get(7, ip("93.184.216.34")), Some("www.example.com"));
        assert_eq!(
            cache.get(8, ip("2606:2800:220:1::248")),
            Some("www.example.com")
        );
    }
}
