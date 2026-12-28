//! Pings and the way to the internet on Linux. What only reads text builds on
//! every system, for its tests.

use std::net::Ipv4Addr;

use crate::ping::Route;

/// The way to `to` in the text of `/proc/net/route`: of the routes that lead
/// there, the narrowest, and then the one with the lowest metric.
fn route_in(table: &str, to: Ipv4Addr) -> Route {
    const UP: u32 = 1;
    // Addresses are the bytes of the network as a number of this machine.
    let address = |hex: &str| u32::from_str_radix(hex, 16).ok().map(u32::to_ne_bytes);
    let best = table
        .lines()
        .skip(1)
        .filter_map(|line| {
            let field: Vec<&str> = line.split_whitespace().collect();
            let (net, mask) = (address(field.get(1)?)?, address(field.get(7)?)?);
            let gateway = Ipv4Addr::from(address(field.get(2)?)?);
            let flags = u32::from_str_radix(field.get(3)?, 16).ok()?;
            let metric: u32 = field.get(6)?.parse().ok()?;
            let (net, mask) = (u32::from_be_bytes(net), u32::from_be_bytes(mask));
            let leads = flags & UP != 0 && u32::from(to) & mask == net;
            leads.then_some((mask, std::cmp::Reverse(metric), gateway))
        })
        .max_by_key(|(mask, metric, _)| (*mask, *metric));
    match best {
        None => Route::None,
        Some((_, _, gateway)) if gateway.is_unspecified() || gateway == to => Route::Direct,
        Some((_, _, gateway)) => Route::Router(gateway),
    }
}

/// The round trip in the output of `ping`, in milliseconds.
fn time_in(output: &str) -> Option<u32> {
    let after = output.split("time=").nth(1)?;
    let ms: f64 = after.split_whitespace().next()?.parse().ok()?;
    Some(ms.round() as u32)
}

/// An echo request. The kernel fills in the checksum and the number that
/// brings the answer back to its socket.
fn request(v6: bool, sequence: u16) -> [u8; 40] {
    let mut packet = [0; 40];
    packet[0] = if v6 { 128 } else { 8 };
    packet[6..8].copy_from_slice(&sequence.to_be_bytes());
    packet
}

/// Whether `packet` answers the request with this number.
fn answers(packet: &[u8], v6: bool, sequence: u16) -> bool {
    let kind = if v6 { 129 } else { 0 };
    packet.first() == Some(&kind) && packet.get(6..8) == Some(&sequence.to_be_bytes()[..])
}

#[cfg(target_os = "linux")]
pub use here::{route, try_ping};

#[cfg(target_os = "linux")]
mod here {
    use std::io::ErrorKind;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
    use std::os::fd::FromRawFd;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU16, Ordering};
    use std::time::{Duration, Instant};

    use super::{answers, request, route_in, time_in};
    use crate::ping::{Route, Unsent};

    const WAIT: Duration = Duration::from_secs(1);

    pub fn route(to: Ipv4Addr) -> Route {
        std::fs::read_to_string("/proc/net/route").map_or(Route::None, |table| route_in(&table, to))
    }

    pub fn try_ping(to: IpAddr) -> Result<Option<u32>, Unsent> {
        match socket(to.is_ipv6()) {
            Some(socket) => echo(&socket, to),
            None => program(to),
        }
    }

    /// A socket for pings alone, which needs no rights where the system lets
    /// its users have one. Most do.
    fn socket(v6: bool) -> Option<UdpSocket> {
        let (family, protocol) = if v6 {
            (libc::AF_INET6, libc::IPPROTO_ICMPV6)
        } else {
            (libc::AF_INET, libc::IPPROTO_ICMP)
        };
        // SAFETY: no pointers, and a descriptor that is returned is owned by
        // nothing else.
        unsafe {
            let fd = libc::socket(family, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, protocol);
            (fd >= 0).then(|| UdpSocket::from_raw_fd(fd))
        }
    }

    fn echo(socket: &UdpSocket, to: IpAddr) -> Result<Option<u32>, Unsent> {
        static SEQUENCE: AtomicU16 = AtomicU16::new(0);
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let v6 = to.is_ipv6();
        let sent = Instant::now();
        // Connected, so that only answers from there arrive.
        socket
            .connect(SocketAddr::new(to, 0))
            .and_then(|()| socket.send(&request(v6, sequence)))
            .map_err(|_| Unsent)?;
        let mut packet = [0; 128];
        loop {
            let left = WAIT.saturating_sub(sent.elapsed());
            if left.is_zero() {
                return Ok(None);
            }
            socket.set_read_timeout(Some(left)).map_err(|_| Unsent)?;
            match socket.recv(&mut packet) {
                Ok(length) if answers(&packet[..length], v6, sequence) => {
                    return Ok(Some((sent.elapsed().as_secs_f64() * 1_000.0).round() as u32));
                }
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return Ok(None);
                }
                // Something on the way says that it cannot be reached.
                Err(_) => return Ok(None),
            }
        }
    }

    /// The system's own `ping`, which has the rights that this app has not.
    fn program(to: IpAddr) -> Result<Option<u32>, Unsent> {
        let done = Command::new("ping")
            .args(["-n", "-c", "1", "-W", "1", &to.to_string()])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(|_| Unsent)?;
        match done.status.code() {
            Some(0) => Ok(time_in(&String::from_utf8_lossy(&done.stdout))),
            Some(1) => Ok(None),
            _ => Err(Unsent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";
    const TO: Ipv4Addr = Ipv4Addr::new(1, 1, 1, 1);

    fn line(net: [u8; 4], gateway: [u8; 4], flags: u32, metric: u32, mask: [u8; 4]) -> String {
        let hex = |a: [u8; 4]| format!("{:08X}", u32::from_ne_bytes(a));
        let (net, gateway, mask) = (hex(net), hex(gateway), hex(mask));
        format!("eth0\t{net}\t{gateway}\t{flags:04X}\t0\t0\t{metric}\t{mask}\t0\t0\t0\n")
    }

    #[test]
    fn the_router_is_that_of_the_best_route() {
        let any = [0; 4];
        let wifi = line(any, [192, 168, 1, 1], 3, 600, any);
        let cable = line(any, [10, 0, 0, 1], 3, 100, any);
        let lan = line([10, 0, 0, 0], any, 1, 100, [255, 0, 0, 0]);
        let to = |lines: &[&String]| {
            let all: String = lines.iter().map(|l| l.as_str()).collect();
            route_in(&format!("{HEAD}{all}"), TO)
        };
        assert_eq!(to(&[&wifi, &lan]), Route::Router([192, 168, 1, 1].into()));
        assert_eq!(
            to(&[&wifi, &cable, &lan]),
            Route::Router([10, 0, 0, 1].into())
        );
        // A VPN takes over with two halves, which are narrower.
        let vpn = line(any, any, 1, 0, [128, 0, 0, 0]);
        assert_eq!(to(&[&cable, &vpn]), Route::Direct);
        assert_eq!(to(&[&lan]), Route::None);
        assert_eq!(to(&[&line(any, [10, 0, 0, 1], 2, 0, any)]), Route::None);
        assert_eq!(route_in("", TO), Route::None);
        assert_eq!(route_in("a\nb c d\n", TO), Route::None);
    }

    #[test]
    fn the_time_is_read_from_what_ping_says() {
        let said = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n\
                    64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=12.6 ms\n";
        assert_eq!(time_in(said), Some(13));
        assert_eq!(time_in("time=3 ms"), Some(3));
        assert_eq!(time_in("1 packets transmitted, 0 received"), None);
    }

    #[test]
    fn only_the_answer_to_this_ping_counts() {
        let mut packet = request(false, 7);
        assert!(!answers(&packet, false, 7), "a request is no answer");
        packet[0] = 0;
        assert!(answers(&packet, false, 7));
        assert!(!answers(&packet, false, 8) && !answers(&packet, true, 7));
        packet[0] = 129;
        assert!(answers(&packet, true, 7));
        assert!(!answers(&[], false, 0) && !answers(&[0], false, 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_pc_answers_itself() {
        let answered = try_ping(std::net::Ipv4Addr::LOCALHOST.into());
        assert!(matches!(answered, Ok(Some(_))), "{answered:?}");
    }
}
