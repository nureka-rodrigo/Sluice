//! Mapping of `Microsoft-Windows-Kernel-Network` events to traffic kinds.

use std::net::IpAddr;

use sluice_core::{Direction, Protocol};

/// Maps a Kernel-Network event id to a direction and protocol, or `None` for
/// events that carry no byte count (connect, accept, retransmit, ...).
///
/// IDs 10/11 and 42/43 are the IPv4 TCP/UDP send/receive events, 26/27 and
/// 58/59 their IPv6 counterparts.
pub fn map_event_id(id: u16) -> Option<(Direction, Protocol)> {
    match id {
        10 | 26 => Some((Direction::Up, Protocol::Tcp)),
        11 | 27 => Some((Direction::Down, Protocol::Tcp)),
        42 | 58 => Some((Direction::Up, Protocol::Udp)),
        43 | 59 => Some((Direction::Down, Protocol::Udp)),
        _ => None,
    }
}

/// True for `127.0.0.0/8`, `::1`, and IPv4-mapped IPv6 loopback (`::ffff:127.x`).
pub fn is_loopback(addr: &IpAddr) -> bool {
    match addr {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::{Direction, Protocol};

    #[test]
    fn maps_all_eight_kernel_network_ids() {
        use Direction::*;
        use Protocol::*;
        for (id, want) in [
            (10, (Up, Tcp)),
            (11, (Down, Tcp)),
            (26, (Up, Tcp)),
            (27, (Down, Tcp)),
            (42, (Up, Udp)),
            (43, (Down, Udp)),
            (58, (Up, Udp)),
            (59, (Down, Udp)),
        ] {
            assert_eq!(map_event_id(id), Some(want), "id {id}");
        }
        assert_eq!(map_event_id(12), None); // TCP connect: not a byte event
    }

    #[test]
    fn loopback_v4_v6() {
        assert!(is_loopback(&"127.0.0.1".parse().unwrap()));
        assert!(is_loopback(&"127.8.9.10".parse().unwrap()));
        assert!(is_loopback(&"::1".parse().unwrap()));
        assert!(is_loopback(&"::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_loopback(&"192.168.1.10".parse().unwrap()));
        assert!(!is_loopback(&"::ffff:8.8.8.8".parse().unwrap()));
    }
}
