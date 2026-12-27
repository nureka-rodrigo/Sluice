//! Reading the lines of `/proc/net/tcp`, `tcp6`, `udp` and `udp6`.

use std::net::IpAddr;

use sluice_core::{canonical, Protocol, TableState};

/// One socket of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Socket {
    pub local_port: u16,
    /// `None` for a listener or a UDP socket that is not connected.
    pub remote: Option<(IpAddr, u16)>,
    /// `None` for UDP.
    pub state: Option<TableState>,
    /// The socket's inode, by which its process is found.
    pub inode: u64,
}

/// The socket on `line`, or `None` for the heading and for sockets that are
/// not listed: in `TIME_WAIT`, which belong to no process any more, and with
/// a loopback remote, as loopback traffic is not counted either.
pub fn read_line(protocol: Protocol, line: &str) -> Option<Socket> {
    let mut fields = line.split_ascii_whitespace().skip(1);
    let (_, local_port) = end(fields.next()?)?;
    let (ip, port) = end(fields.next()?)?;
    let state = state(fields.next()?)?;
    // Queues, timers, retransmits, owner and timeout come before the inode.
    let inode = fields.nth(5)?.parse().ok()?;
    if protocol == Protocol::Tcp && state == TableState::TimeWait {
        return None;
    }
    let remote = (port != 0 || !ip.is_unspecified()).then_some((ip, port));
    if remote.is_some_and(|(ip, _)| ip.is_loopback()) {
        return None;
    }
    Some(Socket {
        local_port,
        remote,
        state: (protocol == Protocol::Tcp).then_some(state),
        inode,
    })
}

/// An address and port, as in `0100007F:0050`. The kernel prints the address
/// as 32-bit numbers in its own byte order, and the port as a plain number.
fn end(text: &str) -> Option<(IpAddr, u16)> {
    let (address, port) = text.split_once(':')?;
    if !address.is_ascii() {
        return None;
    }
    let word = |at: usize| -> Option<[u8; 4]> {
        let digits = address.get(at * 8..at * 8 + 8)?;
        Some(u32::from_str_radix(digits, 16).ok()?.to_ne_bytes())
    };
    let ip = match address.len() {
        8 => IpAddr::from(word(0)?),
        32 => {
            let mut bytes = [0; 16];
            for (i, part) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *part = word(i)?;
            }
            canonical(IpAddr::from(bytes))
        }
        _ => return None,
    };
    Some((ip, u16::from_str_radix(port, 16).ok()?))
}

/// The kernel's `TCP_ESTABLISHED` and so on.
fn state(text: &str) -> Option<TableState> {
    Some(match u8::from_str_radix(text, 16).ok()? {
        1 => TableState::Established,
        2 => TableState::SynSent,
        // 12 is a connection being accepted, before it has a full socket.
        3 | 12 => TableState::SynReceived,
        4 => TableState::FinWait1,
        5 => TableState::FinWait2,
        6 => TableState::TimeWait,
        7 => TableState::Closed,
        8 => TableState::CloseWait,
        9 => TableState::LastAck,
        10 => TableState::Listen,
        11 => TableState::Closing,
        _ => return None,
    })
}

#[cfg(all(test, target_endian = "little"))]
mod tests {
    use super::*;

    const HEADING: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode";

    fn line(local: &str, remote: &str, state: &str) -> String {
        format!("   3: {local} {remote} {state} 00000000:00000000 02:000A7D8C 00000000  1000        0 48213 2 0000000000000000 20 4 30 10 -1")
    }

    #[test]
    fn a_connection_is_read() {
        let found = read_line(Protocol::Tcp, &line("0A01A8C0:C350", "22D8B85D:01BB", "01"));
        assert_eq!(
            found,
            Some(Socket {
                local_port: 50_000,
                remote: Some(("93.184.216.34".parse().unwrap(), 443)),
                state: Some(TableState::Established),
                inode: 48_213,
            })
        );
    }

    #[test]
    fn ipv6_is_read_and_mapped_ipv4_is_plain() {
        let any = "00000000000000000000000000000000:C350";
        let v6 = line(any, "00470626000000000000000011110000:01BB", "01");
        assert_eq!(
            read_line(Protocol::Tcp, &v6).unwrap().remote,
            Some(("2606:4700::1111".parse().unwrap(), 443))
        );
        let mapped = line(any, "0000000000000000FFFF000001010101:0035", "01");
        assert_eq!(
            read_line(Protocol::Udp, &mapped),
            Some(Socket {
                local_port: 50_000,
                remote: Some(("1.1.1.1".parse().unwrap(), 53)),
                state: None,
                inode: 48_213,
            })
        );
    }

    #[test]
    fn a_listener_has_no_remote_even_on_loopback() {
        let found =
            read_line(Protocol::Tcp, &line("0100007F:0277", "00000000:0000", "0A")).unwrap();
        assert_eq!(found.remote, None);
        assert_eq!(found.state, Some(TableState::Listen));
        let udp = read_line(Protocol::Udp, &line("00000000:14E9", "00000000:0000", "07")).unwrap();
        assert_eq!((udp.remote, udp.state), (None, None));
    }

    #[test]
    fn what_is_not_counted_is_not_listed() {
        let to = |remote: &str, state: &str| {
            read_line(Protocol::Tcp, &line("0A01A8C0:C350", remote, state))
        };
        assert_eq!(to("22D8B85D:01BB", "06"), None);
        assert_eq!(to("0100007F:01BB", "01"), None);
        let v6 = line(
            "00000000000000000000000001000000:C350",
            "00000000000000000000000001000000:0050",
            "01",
        );
        assert_eq!(read_line(Protocol::Tcp, &v6), None);
    }

    #[test]
    fn other_text_is_refused() {
        let good = line("0A01A8C0:C350", "22D8B85D:01BB", "01");
        for text in ["", "  0:", HEADING, "0: x y z"] {
            assert_eq!(read_line(Protocol::Tcp, text), None, "{text:?}");
        }
        for end in 0..good.len() {
            let _ = read_line(Protocol::Tcp, &good[..end]);
        }
        assert_eq!(
            read_line(Protocol::Tcp, &line("0A01A8:C350", "22D8B85D:01BB", "01")),
            None
        );
        assert_eq!(
            read_line(Protocol::Tcp, &line("0A01A8C0:C350", "22D8B85D:01BB", "0D")),
            None
        );
    }
}
