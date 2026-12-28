//! Real traffic between two network namespaces, counted by the real capture.
//! Needs root and changes the network setup of the machine for as long as it
//! runs, so it is ignored by default. CI runs it with `--ignored`.

#![cfg(target_os = "linux")]

use std::collections::HashMap;
use std::io::Write;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::AsRawFd;
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use sluice_capture_linux::EbpfCapture;
use sluice_core::{AppResolver, Capture, ConnectionSource, Direction, Protocol};

const NAMESPACE: &str = "sluice-test";
const LINK: &str = "sluice-t0";
const HERE: [&str; 2] = ["10.213.77.1/24", "fd21:3::1/64"];
const THERE: [&str; 2] = ["10.213.77.2/24", "fd21:3::2/64"];
const TCP_PORT: u16 = 7001;
const UDP_PORT: u16 = 7002;

const TCP_UP: usize = 5_000_000;
const TCP_DOWN: usize = 3_000_000;
const PACKET: usize = 1_000;
const PACKETS: usize = 200;

/// Set for the process that makes the traffic.
const ROLE: &str = "SLUICE_TEST_CHILD";

fn ip(args: &str) {
    let done = Command::new("ip").args(args.split(' ')).output().unwrap();
    let error = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "ip {args}: {error}");
}

/// The other end of a cable, in a namespace of its own.
struct Net;

impl Net {
    fn new() -> Self {
        let _ = Command::new("ip")
            .args(["netns", "del", NAMESPACE])
            .output();
        let _ = Command::new("ip").args(["link", "del", LINK]).output();
        ip(&format!("netns add {NAMESPACE}"));
        let net = Net;
        ip(&format!(
            "link add {LINK} type veth peer name eth0 netns {NAMESPACE}"
        ));
        for (address, other) in HERE.iter().zip(THERE) {
            // No wait for duplicate address detection, which only IPv6 has.
            let nodad = if address.contains(':') { " nodad" } else { "" };
            ip(&format!("addr add {address} dev {LINK}{nodad}"));
            ip(&format!("-n {NAMESPACE} addr add {other} dev eth0{nodad}"));
        }
        ip(&format!("link set {LINK} up"));
        ip(&format!("-n {NAMESPACE} link set eth0 up"));
        net
    }

    /// Runs `serve` on a thread that is in the namespace, and waits until it
    /// says that it listens.
    fn serve(&self, serve: impl FnOnce(mpsc::Sender<()>) + Send + 'static) {
        let (ready, listens) = mpsc::channel();
        std::thread::spawn(move || {
            let namespace = std::fs::File::open(format!("/run/netns/{NAMESPACE}")).unwrap();
            // SAFETY: the descriptor is open, and only this thread moves.
            let moved = unsafe { libc::setns(namespace.as_raw_fd(), libc::CLONE_NEWNET) };
            assert_eq!(moved, 0, "{}", std::io::Error::last_os_error());
            serve(ready);
        });
        listens.recv_timeout(Duration::from_secs(10)).unwrap();
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        // Takes the cable with it.
        let _ = Command::new("ip")
            .args(["netns", "del", NAMESPACE])
            .output();
    }
}

fn there(port: u16) -> [SocketAddr; 2] {
    THERE.map(|address| {
        let ip: IpAddr = address.split('/').next().unwrap().parse().unwrap();
        SocketAddr::new(ip, port)
    })
}

fn echo(socket: UdpSocket) {
    let mut packet = [0; 2 * PACKET];
    while let Ok((length, from)) = socket.recv_from(&mut packet) {
        let _ = socket.send_to(&packet[..length], from);
    }
}

/// Answers every question with 10.213.77.2.
fn dns_server(socket: UdpSocket) {
    let mut packet = [0; 512];
    while let Ok((length, from)) = socket.recv_from(&mut packet) {
        let mut answer = packet[..length].to_vec();
        // An answer, without an error, holding one record.
        answer[2..4].copy_from_slice(&[0x81, 0x80]);
        answer[6..8].copy_from_slice(&[0, 1]);
        // For the name at offset 12: type A, class IN, a minute, 4 bytes.
        answer.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 10, 213, 77, 2]);
        let _ = socket.send_to(&answer, from);
    }
}

/// Not a test of its own: `counts_match_what_was_sent` runs it as another
/// process, whose traffic is what is counted.
#[test]
#[ignore = "run by the other test"]
fn child() {
    if std::env::var_os(ROLE).is_none() {
        return;
    }
    // What a resolver sends for the address of `files.sluice.test`.
    let mut question = vec![0x12, 0x34, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in ["files", "sluice", "test"] {
        question.push(label.len() as u8);
        question.extend(label.as_bytes());
    }
    question.extend([0, 0, 1, 0, 1]);
    let dns = UdpSocket::bind("0.0.0.0:0").unwrap();
    dns.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    dns.send_to(&question, there(53)[0]).unwrap();
    dns.recv_from(&mut [0; 512]).unwrap();

    for to in there(TCP_PORT) {
        let mut stream = TcpStream::connect(to).unwrap();
        stream.write_all(&vec![0; TCP_UP]).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        // Looked at but not taken, which must not count.
        stream.peek(&mut [0; 4096]).unwrap();
        let mut half = vec![0; TCP_DOWN / 2];
        // One call that waits for all of it.
        // SAFETY: the buffer is as long as stated.
        let read = unsafe {
            libc::recv(
                stream.as_raw_fd(),
                half.as_mut_ptr().cast(),
                half.len(),
                libc::MSG_WAITALL,
            )
        };
        assert_eq!(read, half.len() as isize);
        let rest = std::io::copy(&mut stream, &mut std::io::sink()).unwrap();
        assert_eq!(rest as usize, TCP_DOWN - half.len());
    }
    // One socket for both, as browsers do: IPv4 goes through the IPv6 calls.
    let udp = UdpSocket::bind("[::]:0").unwrap();
    udp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut packet = [0; 2 * PACKET];
    for to in there(UDP_PORT) {
        let to = match to.ip() {
            IpAddr::V4(v4) => SocketAddr::new(v4.to_ipv6_mapped().into(), to.port()),
            IpAddr::V6(_) => to,
        };
        for _ in 0..PACKETS {
            udp.send_to(&[2; PACKET], to).unwrap();
            udp.peek_from(&mut packet).unwrap();
            udp.recv_from(&mut packet).unwrap();
        }
    }
    // Loopback does not count.
    let own = UdpSocket::bind("127.0.0.1:0").unwrap();
    own.send_to(&[3; PACKET], own.local_addr().unwrap())
        .unwrap();
    own.recv_from(&mut packet).unwrap();
}

#[track_caller]
fn near(what: &str, counted: u64, sent: usize) {
    let off = counted.abs_diff(sent as u64);
    assert!(
        off * 100 <= sent as u64,
        "{what}: counted {counted} of {sent}"
    );
}

#[test]
#[ignore = "needs root; CI runs it with --ignored"]
fn counts_match_what_was_sent() {
    let net = Net::new();
    net.serve(|ready| {
        let v4 = TcpListener::bind(there(TCP_PORT)[0]).unwrap();
        let v6 = TcpListener::bind(there(TCP_PORT)[1]).unwrap();
        let [udp4, udp6] = there(UDP_PORT).map(|a| UdpSocket::bind(a).unwrap());
        let dns = UdpSocket::bind(there(53)[0]).unwrap();
        ready.send(()).unwrap();
        // In turn, as the child does.
        std::thread::spawn(|| echo(udp4));
        std::thread::spawn(|| echo(udp6));
        std::thread::spawn(|| dns_server(dns));
        std::thread::spawn(|| {
            // Takes all that is sent, then answers.
            let accept = |listener: TcpListener| {
                let mut stream = listener.accept().unwrap().0;
                std::io::copy(&mut stream, &mut std::io::sink()).unwrap();
                stream.write_all(&vec![1; TCP_DOWN]).unwrap();
            };
            accept(v4);
            accept(v6);
        });
    });

    // A hook that could not be attached is only warned about.
    tracing_subscriber::fmt().with_ansi(false).init();
    let mut capture = EbpfCapture::new().unwrap();
    let mut resolver = capture.resolver();
    let mut source = capture.connection_source().unwrap();
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();

    let exe = std::env::current_exe().unwrap();
    let mut child = Command::new(&exe)
        .args(["--ignored", "--exact", "child", "--nocapture"])
        .env(ROLE, "1")
        .spawn()
        .unwrap();
    let pid = child.id();

    let mut processes: HashMap<(Protocol, Direction), u64> = HashMap::new();
    let mut flows: HashMap<(Protocol, IpAddr, u16), (u64, u64)> = HashMap::new();
    let (mut deltas, mut flow_deltas) = (Vec::new(), Vec::new());
    let mut read = |capture: &mut EbpfCapture, source: &mut dyn ConnectionSource| {
        deltas.clear();
        flow_deltas.clear();
        capture.drain(&mut deltas).unwrap();
        assert_eq!(source.drain_flows(&mut flow_deltas).unwrap(), 0);
        for d in deltas.iter().filter(|d| d.pid == pid) {
            *processes.entry((d.protocol, d.direction)).or_default() += d.bytes;
        }
        for f in flow_deltas.iter().filter(|f| f.key.pid == pid) {
            assert_ne!(f.key.local_port, 0);
            let sum = flows
                .entry((f.key.protocol, f.key.remote_ip, f.key.remote_port))
                .or_default();
            sum.0 += f.down;
            sum.1 += f.up;
        }
    };
    // Read while it runs, as the service does.
    let status = loop {
        read(&mut capture, &mut source);
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(status.success());
    std::thread::sleep(Duration::from_millis(500));
    read(&mut capture, &mut source);
    println!("processes: {processes:?}\nflows: {flows:?}");

    use {Direction::*, Protocol::*};
    near("TCP sent", processes[&(Tcp, Up)], 2 * TCP_UP);
    near("TCP received", processes[&(Tcp, Down)], 2 * TCP_DOWN);
    near("UDP sent", processes[&(Udp, Up)], 2 * PACKETS * PACKET);
    near(
        "UDP received",
        processes[&(Udp, Down)],
        2 * PACKETS * PACKET,
    );
    for to in there(TCP_PORT) {
        let (down, up) = flows[&(Tcp, to.ip(), to.port())];
        near("TCP flow sent", up, TCP_UP);
        near("TCP flow received", down, TCP_DOWN);
    }
    for to in there(UDP_PORT) {
        let (down, up) = flows[&(Udp, to.ip(), to.port())];
        near("UDP flow sent", up, PACKETS * PACKET);
        near("UDP flow received", down, PACKETS * PACKET);
    }
    assert!(
        !flows.keys().any(|(_, ip, _)| ip.is_loopback()),
        "loopback was counted: {flows:?}"
    );

    // It has exited, and is still known.
    assert_eq!(resolver.resolve(pid).app.0, exe.to_string_lossy());
    assert_eq!(
        source.host_name(pid, there(53)[0].ip()).as_deref(),
        Some("files.sluice.test")
    );

    let mut rows = Vec::new();
    source.table(&mut rows).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(
        rows.iter()
            .any(|r| r.pid == std::process::id() && r.local_port == port),
        "{rows:?}"
    );
}
