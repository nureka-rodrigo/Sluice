//! Network-level types shared by the capture backends and the daemon: flow
//! keys and deltas, owner-table rows, and the LAN/WAN scope rule.

use std::net::IpAddr;

use crate::types::{Pid, Protocol};

/// One flow: a process's socket pair. The local address is omitted because a
/// flow is attributed by local port and the remote endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FlowKey {
    pub pid: Pid,
    pub protocol: Protocol,
    pub local_port: u16,
    pub remote_ip: IpAddr,
    pub remote_port: u16,
}

/// Bytes seen on one flow since the previous drain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowDelta {
    pub key: FlowKey,
    pub down: u64,
    pub up: u64,
}

/// TCP connection state as reported by the OS owner table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TableState {
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
    TimeWait,
    DeleteTcb,
    Closed,
}

/// One row of the OS TCP or UDP owner table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub pid: Pid,
    pub protocol: Protocol,
    pub local_port: u16,
    /// `None` for listeners and unconnected UDP sockets.
    pub remote: Option<(IpAddr, u16)>,
    /// `None` for UDP.
    pub state: Option<TableState>,
}

/// Turn an IPv4-mapped IPv6 address (`::ffff:a.b.c.d`) into plain IPv4;
/// anything else is returned unchanged.
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// True when traffic to `ip` stays on the local network: private (RFC 1918),
/// carrier-grade NAT (`100.64.0.0/10`), link-local, unique-local, multicast
/// or broadcast. IPv4-mapped IPv6 addresses are judged as IPv4.
pub fn is_local_network(ip: IpAddr) -> bool {
    match canonical(ip) {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || (a == 100 && (64..=127).contains(&b))
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            v6.is_multicast()
                || (first & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (first & 0xffc0) == 0xfe80 // fe80::/10 link local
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
    fn local_network_ranges() {
        for s in [
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "100.64.0.1",
            "100.127.255.255",
            "169.254.9.9",
            "224.0.0.251",
            "239.255.255.250",
            "255.255.255.255",
            "fe80::1",
            "fd12::1",
            "ff02::fb",
            "::ffff:192.168.0.1",
        ] {
            assert!(is_local_network(ip(s)), "{s} should be local");
        }
    }

    #[test]
    fn internet_ranges() {
        for s in [
            "8.8.8.8",
            "172.32.0.1",
            "100.128.0.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
        ] {
            assert!(!is_local_network(ip(s)), "{s} should be internet");
        }
    }

    #[test]
    fn canonical_unmaps_v4() {
        assert_eq!(canonical(ip("::ffff:1.2.3.4")), ip("1.2.3.4"));
        assert_eq!(canonical(ip("2001:db8::1")), ip("2001:db8::1"));
    }
}
