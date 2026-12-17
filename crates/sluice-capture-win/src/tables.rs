//! The OS TCP and UDP owner tables: which process owns which socket, and the
//! state of each TCP connection.
//!
//! `GetExtendedTcpTable` / `GetExtendedUdpTable` fill a caller-supplied
//! buffer with a `dwNumEntries` header followed by that many fixed-size rows.
//! [`TableReader`] keeps one buffer between calls. The row conversion helpers
//! are pure so they test without the OS.

use std::ffi::c_void;
use std::mem::{align_of, size_of};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use sluice_core::{canonical, Error, Protocol, Result, TableRow, TableState};
use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

use crate::events::is_loopback;

/// A table that keeps changing between the size query and the read is tried
/// this many times before the read fails.
const MAX_ATTEMPTS: usize = 8;
/// Extra room asked for on top of the size the OS reports, as a fraction
/// (1/4), because the table can grow before the next call.
const GROWTH_SLACK_DIV: usize = 4;
/// The `dwNumEntries` header that precedes the rows.
const HEADER_LEN: usize = size_of::<u32>();

/// Reads the owner tables into one buffer that is kept between calls and
/// grows when the OS asks for more room.
#[derive(Default)]
pub struct TableReader {
    /// `u32` words, so the rows (all 4-aligned) can be read in place.
    buf: Vec<u32>,
}

impl TableReader {
    /// Appends the current rows of all four tables (TCP and UDP, IPv4 and
    /// IPv6) to `out`, minus `TIME_WAIT` rows and rows to a loopback remote.
    /// Fails if any table cannot be read; `out` may then hold the rows of the
    /// tables read before it.
    pub fn read(&mut self, out: &mut Vec<TableRow>) -> Result<()> {
        self.fetch("TCP IPv4", |p, size| {
            // SAFETY: `p`/`size` describe the reader's own buffer, which
            // outlives the call; the OS writes at most `*size` bytes.
            unsafe {
                GetExtendedTcpTable(p, size, 0, u32::from(AF_INET), TCP_TABLE_OWNER_PID_ALL, 0)
            }
        })?;
        extend(out, self.rows::<MIB_TCPROW_OWNER_PID>(), tcp4_row);

        self.fetch("TCP IPv6", |p, size| {
            // SAFETY: as above.
            unsafe {
                GetExtendedTcpTable(p, size, 0, u32::from(AF_INET6), TCP_TABLE_OWNER_PID_ALL, 0)
            }
        })?;
        extend(out, self.rows::<MIB_TCP6ROW_OWNER_PID>(), tcp6_row);

        self.fetch("UDP IPv4", |p, size| {
            // SAFETY: as above.
            unsafe { GetExtendedUdpTable(p, size, 0, u32::from(AF_INET), UDP_TABLE_OWNER_PID, 0) }
        })?;
        extend(out, self.rows::<MIB_UDPROW_OWNER_PID>(), udp4_row);

        self.fetch("UDP IPv6", |p, size| {
            // SAFETY: as above.
            unsafe { GetExtendedUdpTable(p, size, 0, u32::from(AF_INET6), UDP_TABLE_OWNER_PID, 0) }
        })?;
        extend(out, self.rows::<MIB_UDP6ROW_OWNER_PID>(), udp6_row);
        Ok(())
    }

    /// Calls `get` until the table fits the buffer, growing it on
    /// `ERROR_INSUFFICIENT_BUFFER`. Gives up after [`MAX_ATTEMPTS`].
    fn fetch(
        &mut self,
        what: &str,
        mut get: impl FnMut(*mut c_void, *mut u32) -> u32,
    ) -> Result<()> {
        for _ in 0..MAX_ATTEMPTS {
            let mut size = u32::try_from(self.buf.len() * size_of::<u32>()).unwrap_or(u32::MAX);
            match get(self.buf.as_mut_ptr().cast(), &mut size) {
                NO_ERROR => return Ok(()),
                ERROR_INSUFFICIENT_BUFFER => {
                    // `size` is now the size the OS needs.
                    let need = (size as usize).div_ceil(size_of::<u32>());
                    self.buf.resize(need + need / GROWTH_SLACK_DIV + 1, 0);
                }
                code => {
                    return Err(Error::Backend(format!(
                        "could not read the {what} table (error {code})"
                    )))
                }
            }
        }
        Err(Error::Backend(format!(
            "the {what} table kept changing size; gave up after {MAX_ATTEMPTS} attempts"
        )))
    }

    /// The rows the last successful [`fetch`](Self::fetch) left in the
    /// buffer. `T` must be one of the `MIB_*ROW_OWNER_PID` row types.
    fn rows<T>(&self) -> &[T] {
        const { assert!(align_of::<T>() <= align_of::<u32>()) };
        let Some(&count) = self.buf.first() else {
            return &[];
        };
        let bytes = self.buf.len() * size_of::<u32>();
        // Never trust the count beyond what the buffer holds.
        let fits = (bytes - HEADER_LEN) / size_of::<T>();
        let count = (count as usize).min(fits);
        // SAFETY: the buffer is `u32`-aligned and `T` needs at most that;
        // the rows start one `u32` in, so they stay aligned. `count` rows
        // fit in the buffer (checked above). The OS wrote them, and every
        // `T` here is plain integers/bytes, valid for any bit pattern.
        unsafe { std::slice::from_raw_parts(self.buf.as_ptr().add(1).cast::<T>(), count) }
    }
}

/// One-shot [`TableReader::read`] with a fresh buffer. Anything that reads
/// repeatedly should keep a [`TableReader`] instead, to reuse its buffer.
pub fn read_tables(out: &mut Vec<TableRow>) -> Result<()> {
    TableReader::default().read(out)
}

/// Appends the converted rows that pass [`keep`].
fn extend<T>(out: &mut Vec<TableRow>, rows: &[T], convert: fn(&T) -> TableRow) {
    out.extend(rows.iter().map(convert).filter(keep));
}

/// `TIME_WAIT` rows are never listed. Rows to a loopback remote are dropped,
/// matching the ETW capture's loopback rule; loopback listeners (no remote)
/// are local services and stay.
fn keep(row: &TableRow) -> bool {
    if row.state == Some(TableState::TimeWait) {
        return false;
    }
    !row.remote.is_some_and(|(ip, _)| is_loopback(&ip))
}

/// `MIB_TCP_STATE`: 1 = closed through 12 = delete TCB. Unknown values count
/// as closed.
fn tcp_state(dw: u32) -> TableState {
    match dw {
        2 => TableState::Listen,
        3 => TableState::SynSent,
        4 => TableState::SynReceived,
        5 => TableState::Established,
        6 => TableState::FinWait1,
        7 => TableState::FinWait2,
        8 => TableState::CloseWait,
        9 => TableState::Closing,
        10 => TableState::LastAck,
        11 => TableState::TimeWait,
        12 => TableState::DeleteTcb,
        _ => TableState::Closed,
    }
}

/// A port as the tables store it: network byte order in the low 16 bits of a
/// `u32` (the upper 16 bits are unused and may hold garbage).
fn port(dw: u32) -> u16 {
    u16::from_be((dw & 0xffff) as u16)
}

/// The remote end of a connection; `None` for the unspecified address, which
/// is how listeners and unconnected UDP sockets show up.
fn remote(ip: IpAddr, port: u16) -> Option<(IpAddr, u16)> {
    (!ip.is_unspecified()).then_some((canonical(ip), port))
}

/// A v4 address as the tables store it: the first octet in the lowest byte.
fn v4(dw: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(dw.to_le_bytes()))
}

fn v6(octets: [u8; 16]) -> IpAddr {
    IpAddr::V6(Ipv6Addr::from(octets))
}

fn tcp4_row(r: &MIB_TCPROW_OWNER_PID) -> TableRow {
    TableRow {
        pid: r.dwOwningPid,
        protocol: Protocol::Tcp,
        local_port: port(r.dwLocalPort),
        remote: remote(v4(r.dwRemoteAddr), port(r.dwRemotePort)),
        state: Some(tcp_state(r.dwState)),
    }
}

fn tcp6_row(r: &MIB_TCP6ROW_OWNER_PID) -> TableRow {
    TableRow {
        pid: r.dwOwningPid,
        protocol: Protocol::Tcp,
        local_port: port(r.dwLocalPort),
        remote: remote(v6(r.ucRemoteAddr), port(r.dwRemotePort)),
        state: Some(tcp_state(r.dwState)),
    }
}

fn udp4_row(r: &MIB_UDPROW_OWNER_PID) -> TableRow {
    TableRow {
        pid: r.dwOwningPid,
        protocol: Protocol::Udp,
        local_port: port(r.dwLocalPort),
        remote: None,
        state: None,
    }
}

fn udp6_row(r: &MIB_UDP6ROW_OWNER_PID) -> TableRow {
    TableRow {
        pid: r.dwOwningPid,
        protocol: Protocol::Udp,
        local_port: port(r.dwLocalPort),
        remote: None,
        state: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn port_dw(port: u16) -> u32 {
        // Network order in the low 16 bits: the first byte in memory is the
        // high byte of the port.
        u32::from(port.to_be())
    }

    #[test]
    fn tcp_state_maps_all() {
        use TableState::*;
        let expected = [
            Closed,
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
        ];
        // The OS numbers the states 1..=12 (MIB_TCP_STATE_CLOSED = 1).
        for (i, want) in expected.into_iter().enumerate() {
            assert_eq!(tcp_state(i as u32 + 1), want, "state {}", i + 1);
        }
        // Anything unknown is treated as closed.
        assert_eq!(tcp_state(0), Closed);
        assert_eq!(tcp_state(99), Closed);
    }

    #[test]
    fn tcp4_row_converts_ports_and_addrs() {
        let r = MIB_TCPROW_OWNER_PID {
            dwState: 5,
            dwLocalAddr: u32::from_le_bytes([192, 168, 1, 7]),
            dwLocalPort: u32::from_le_bytes([0x01, 0xBB, 0, 0]),
            dwRemoteAddr: u32::from_le_bytes([93, 184, 216, 34]),
            dwRemotePort: port_dw(51234),
            dwOwningPid: 4242,
        };
        let row = tcp4_row(&r);
        assert_eq!(row.pid, 4242);
        assert_eq!(row.protocol, Protocol::Tcp);
        assert_eq!(row.local_port, 443);
        assert_eq!(row.state, Some(TableState::Established));
        assert_eq!(
            row.remote,
            Some((IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), 51234))
        );
    }

    #[test]
    fn tcp6_row_converts_ports_and_addrs() {
        let remote: Ipv6Addr = "2606:4700::1111".parse().unwrap();
        let r = MIB_TCP6ROW_OWNER_PID {
            ucLocalAddr: Ipv6Addr::LOCALHOST.octets(),
            dwLocalScopeId: 7,
            dwLocalPort: port_dw(8080),
            ucRemoteAddr: remote.octets(),
            dwRemoteScopeId: 0,
            dwRemotePort: port_dw(443),
            dwState: 5,
            dwOwningPid: 9,
        };
        let row = tcp6_row(&r);
        assert_eq!(row.local_port, 8080);
        assert_eq!(row.remote, Some((IpAddr::V6(remote), 443)));
        assert_eq!(row.state, Some(TableState::Established));
    }

    #[test]
    fn v4_mapped_remote_is_unmapped() {
        let mapped: Ipv6Addr = "::ffff:1.2.3.4".parse().unwrap();
        let r = MIB_TCP6ROW_OWNER_PID {
            ucRemoteAddr: mapped.octets(),
            dwRemotePort: port_dw(80),
            dwState: 5,
            ..Default::default()
        };
        assert_eq!(
            tcp6_row(&r).remote,
            Some((IpAddr::V4(Ipv4Addr::new(1, 2, 3, 4)), 80))
        );
    }

    #[test]
    fn listener_has_no_remote() {
        let r = MIB_TCPROW_OWNER_PID {
            dwState: 2,
            dwLocalPort: port_dw(80),
            dwOwningPid: 1,
            ..Default::default()
        };
        let row = tcp4_row(&r);
        assert_eq!(row.state, Some(TableState::Listen));
        assert_eq!(row.remote, None);

        let r6 = MIB_TCP6ROW_OWNER_PID {
            dwState: 2,
            dwLocalPort: port_dw(80),
            ..Default::default()
        };
        assert_eq!(tcp6_row(&r6).remote, None);
    }

    #[test]
    fn udp_rows_have_no_state() {
        let r = MIB_UDPROW_OWNER_PID {
            dwLocalAddr: 0,
            dwLocalPort: port_dw(5353),
            dwOwningPid: 77,
        };
        let row = udp4_row(&r);
        assert_eq!(row.protocol, Protocol::Udp);
        assert_eq!(row.local_port, 5353);
        assert_eq!(row.pid, 77);
        assert_eq!(row.remote, None);
        assert_eq!(row.state, None);

        let r6 = MIB_UDP6ROW_OWNER_PID {
            dwLocalPort: port_dw(5353),
            dwOwningPid: 78,
            ..Default::default()
        };
        let row6 = udp6_row(&r6);
        assert_eq!(row6.protocol, Protocol::Udp);
        assert_eq!(row6.local_port, 5353);
        assert_eq!(row6.state, None);
    }

    fn established(remote: &str) -> TableRow {
        TableRow {
            pid: 1,
            protocol: Protocol::Tcp,
            local_port: 50000,
            remote: Some((remote.parse().unwrap(), 443)),
            state: Some(TableState::Established),
        }
    }

    #[test]
    fn time_wait_skipped() {
        let mut row = established("8.8.8.8");
        assert!(keep(&row));
        row.state = Some(TableState::TimeWait);
        assert!(!keep(&row));
    }

    #[test]
    fn loopback_remote_dropped_but_loopback_listener_kept() {
        for remote in ["127.0.0.1", "127.8.9.10", "::1", "::ffff:127.0.0.1"] {
            assert!(!keep(&established(remote)), "{remote} should be dropped");
        }
        assert!(keep(&established("192.168.1.2")));

        let listener = TableRow {
            pid: 1,
            protocol: Protocol::Tcp,
            local_port: 8080,
            remote: None,
            state: Some(TableState::Listen),
        };
        assert!(keep(&listener));
    }

    #[test]
    fn read_tables_lists_own_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut rows = Vec::new();
        read_tables(&mut rows).unwrap();
        let mine = rows.iter().any(|r| {
            r.pid == std::process::id()
                && r.protocol == Protocol::Tcp
                && r.local_port == port
                && r.state == Some(TableState::Listen)
                && r.remote.is_none()
        });
        assert!(mine, "own listener on port {port} not found");
    }

    #[test]
    fn reader_reuses_its_buffer_across_calls() {
        let mut reader = TableReader::default();
        assert!(reader.buf.is_empty());
        let mut rows = Vec::new();
        reader.read(&mut rows).unwrap();
        assert!(!rows.is_empty());
        let grown = reader.buf.len();
        assert!(grown > 0);
        // A second read fits the same buffer; it is not shrunk or replaced.
        reader.read(&mut rows).unwrap();
        assert!(reader.buf.len() >= grown);
    }

    #[test]
    fn fetch_gives_up_when_the_table_keeps_growing() {
        let mut reader = TableReader::default();
        let mut calls = 0;
        let err = reader
            .fetch("test", |_, size| {
                calls += 1;
                // SAFETY: `size` is the valid pointer `fetch` passes.
                unsafe { *size += 4096 };
                ERROR_INSUFFICIENT_BUFFER
            })
            .unwrap_err();
        assert_eq!(calls, MAX_ATTEMPTS);
        assert!(err.to_string().contains("gave up"), "{err}");
    }

    #[test]
    fn fetch_reports_os_errors() {
        let mut reader = TableReader::default();
        let err = reader.fetch("test", |_, _| 87).unwrap_err();
        assert!(err.to_string().contains("error 87"), "{err}");
    }

    #[test]
    fn rows_never_read_past_the_buffer() {
        // Header claims 1000 rows; only two fit.
        let mut buf = vec![0; 1 + 2 * size_of::<MIB_UDPROW_OWNER_PID>() / 4];
        buf[0] = 1000;
        let mut reader = TableReader { buf };
        assert_eq!(reader.rows::<MIB_UDPROW_OWNER_PID>().len(), 2);
        reader.buf.clear();
        assert!(reader.rows::<MIB_UDPROW_OWNER_PID>().is_empty());
    }
}
