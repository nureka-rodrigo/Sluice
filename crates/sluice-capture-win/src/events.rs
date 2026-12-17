//! Mapping of `Microsoft-Windows-Kernel-Network` events to traffic kinds.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use sluice_core::{Direction, Pid, Protocol};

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

/// True for the IPv6 send/receive events (26/27, 58/59), whose addresses are
/// 16 bytes long instead of 4.
pub fn is_ipv6_event(id: u16) -> bool {
    matches!(id, 26 | 27 | 58 | 59)
}

/// The fields of a Kernel-Network send/receive event that Sluice uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    pub pid: Pid,
    pub size: u32,
    pub saddr: IpAddr,
    pub daddr: IpAddr,
}

/// Reads a send/receive payload at the manifest's fixed offsets: `PID` (u32)
/// at 0, `size` (u32) at 4, then `daddr` and `saddr` (4 bytes each for IPv4,
/// 16 for IPv6). Trailing fields are ignored. Returns `None` if `buf` is too
/// short. Integers are in native byte order, addresses in network order.
/// Allocation-free, so it is safe to call for every event.
pub fn read_transfer(ipv6: bool, buf: &[u8]) -> Option<Transfer> {
    let addr_len = if ipv6 { 16 } else { 4 };
    let pid = u32::from_ne_bytes(buf.get(0..4)?.try_into().ok()?);
    let size = u32::from_ne_bytes(buf.get(4..8)?.try_into().ok()?);
    let daddr = read_addr(buf.get(8..8 + addr_len)?)?;
    let saddr = read_addr(buf.get(8 + addr_len..8 + 2 * addr_len)?)?;
    Some(Transfer {
        pid,
        size,
        saddr,
        daddr,
    })
}

fn read_addr(bytes: &[u8]) -> Option<IpAddr> {
    if let Ok(v4) = <[u8; 4]>::try_from(bytes) {
        Some(Ipv4Addr::from(v4).into())
    } else {
        <[u8; 16]>::try_from(bytes)
            .ok()
            .map(|v6| Ipv6Addr::from(v6).into())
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

    /// A Kernel-Network send/receive payload: PID, size, daddr, saddr, then
    /// trailing fields (ports, sequence number, ...) that Sluice ignores.
    fn payload(pid: u32, size: u32, daddr: &[u8], saddr: &[u8]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&pid.to_ne_bytes());
        buf.extend_from_slice(&size.to_ne_bytes());
        buf.extend_from_slice(daddr);
        buf.extend_from_slice(saddr);
        buf.extend_from_slice(&[0xAA; 12]);
        buf
    }

    #[test]
    fn reads_ipv4_transfer_at_fixed_offsets() {
        let buf = payload(1234, 512, &[192, 0, 2, 1], &[10, 0, 0, 5]);
        assert_eq!(
            read_transfer(false, &buf),
            Some(Transfer {
                pid: 1234,
                size: 512,
                saddr: "10.0.0.5".parse().unwrap(),
                daddr: "192.0.2.1".parse().unwrap(),
            })
        );
    }

    #[test]
    fn reads_ipv6_transfer_at_fixed_offsets() {
        let daddr: std::net::Ipv6Addr = "2001:db8::1".parse().unwrap();
        let saddr: std::net::Ipv6Addr = "fe80::abcd".parse().unwrap();
        let buf = payload(77, 1500, &daddr.octets(), &saddr.octets());
        assert_eq!(
            read_transfer(true, &buf),
            Some(Transfer {
                pid: 77,
                size: 1500,
                saddr: saddr.into(),
                daddr: daddr.into(),
            })
        );
    }

    #[test]
    fn short_buffer_is_none() {
        let v4 = payload(1, 2, &[1, 2, 3, 4], &[5, 6, 7, 8]);
        assert_eq!(read_transfer(false, &v4[..15]), None);
        assert!(read_transfer(false, &v4[..16]).is_some());
        // An IPv4-sized payload is too short for the IPv6 layout.
        assert_eq!(read_transfer(true, &v4[..16]), None);
        assert_eq!(read_transfer(false, &[]), None);
    }

    #[test]
    fn ipv6_event_ids() {
        for id in [26, 27, 58, 59] {
            assert!(is_ipv6_event(id), "id {id}");
        }
        for id in [10, 11, 42, 43] {
            assert!(!is_ipv6_event(id), "id {id}");
        }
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
