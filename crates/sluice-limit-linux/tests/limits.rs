//! Programs that talk to another network namespace, blocked and capped by the
//! real limiter. Needs root, changes the network setup of the
//! machine and cuts it off for some seconds, so it is ignored by default. CI
//! runs it with `--ignored`.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Mutex, Once};
use std::time::{Duration, Instant};

use sluice_core::{AppId, AppInfo, AppResolver, Applied, Limiter, Lockdown, Pid};
use sluice_limit_linux::{lift_lockdown, LinuxLimiter};

const NAMESPACE: &str = "sluice-limit";
const LINK: &str = "sluice-l0";
const HERE: [&str; 2] = ["10.213.78.1/24", "fd21:4::1/64"];
const THERE: [&str; 2] = ["10.213.78.2/24", "fd21:4::2/64"];
const TCP_PORT: u16 = 7001;
const UDP_PORT: u16 = 7002;
const SINK_PORT: u16 = 7003;
const PATIENCE: Duration = Duration::from_millis(700);

/// Set for the programs that talk.
const ROLE: &str = "SLUICE_TEST_CHILD";
const APPIMAGE: &str = "/nowhere/Thing.AppImage";
const GROUP: &str = "Sluice test";
const PINS: &str = "/sys/fs/bpf/sluice-test";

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

fn echo(mut stream: TcpStream) {
    let mut byte = [0];
    while stream.read_exact(&mut byte).is_ok() && stream.write_all(&byte).is_ok() {}
}

fn ask(stream: &mut TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.write_all(&[1])?;
    stream.read_exact(&mut [0])
}

fn ask_udp(to: SocketAddr) -> std::io::Result<()> {
    // One socket for both, as browsers do, and never connected.
    let socket = UdpSocket::bind("[::]:0")?;
    socket.set_read_timeout(Some(PATIENCE))?;
    let to = match to.ip() {
        IpAddr::V4(v4) => SocketAddr::new(v4.to_ipv6_mapped().into(), to.port()),
        IpAddr::V6(_) => to,
    };
    socket.send_to(&[1], to)?;
    socket.recv_from(&mut [0]).map(|_| ())
}

fn ask_self() -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut stream = TcpStream::connect(listener.local_addr()?)?;
    let other = listener.accept()?.0;
    std::thread::spawn(|| echo(other));
    ask(&mut stream)
}

/// Sends as much as it can, on this many connections, until the end.
fn upload(connections: usize) -> std::io::Result<()> {
    for _ in 0..connections {
        let mut stream = TcpStream::connect(there(SINK_PORT)[0])?;
        std::thread::spawn(move || while stream.write_all(&[0; 16 * 1024]).is_ok() {});
    }
    Ok(())
}

/// About 40 Mbps, as nothing tells it to slow down.
fn upload_udp() -> std::io::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    std::thread::spawn(move || loop {
        for _ in 0..5 {
            let _ = socket.send_to(&[0; 1000], there(SINK_PORT)[0]);
        }
        std::thread::sleep(Duration::from_millis(1));
    });
    Ok(())
}

/// Not a test of its own: copies of this program run it, to be blocked. It
/// does what it is told and says whether that worked.
#[test]
#[ignore = "run by the other test"]
fn child() {
    if std::env::var_os(ROLE).is_none() {
        return;
    }
    let mut open = TcpStream::connect(there(TCP_PORT)[0]).ok();
    for line in std::io::stdin().lines() {
        let new = |i: usize| {
            TcpStream::connect_timeout(&there(TCP_PORT)[i], PATIENCE).and_then(|mut s| ask(&mut s))
        };
        let done = match line.unwrap().as_str() {
            "open" => ask(open.as_mut().unwrap()),
            "new4" => new(0),
            "new6" => new(1),
            "udp4" => ask_udp(there(UDP_PORT)[0]),
            "udp6" => ask_udp(there(UDP_PORT)[1]),
            "self" => ask_self(),
            "upload1" => upload(1),
            "upload4" => upload(4),
            "upload udp" => upload_udp(),
            other => panic!("{other}"),
        };
        match done {
            Ok(()) => println!("=> works"),
            Err(e) => println!("=> cut {e}"),
        }
    }
}

/// A running copy of this program.
struct Talker {
    child: Child,
    answers: BufReader<std::process::ChildStdout>,
}

impl Talker {
    fn start(program: &Path) -> Self {
        let mut child = Command::new(program)
            .args(["--ignored", "--exact", "child", "--nocapture"])
            .env(ROLE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let answers = BufReader::new(child.stdout.take().unwrap());
        Self { child, answers }
    }

    fn can(&mut self, what: &str) -> bool {
        writeln!(self.child.stdin.as_mut().unwrap(), "{what}").unwrap();
        let mut line = String::new();
        loop {
            line.clear();
            assert_ne!(self.answers.read_line(&mut line).unwrap(), 0, "it ended");
            if let Some((_, answer)) = line.split_once("=> ") {
                println!("{what}: {}", answer.trim());
                return answer.trim() == "works";
            }
        }
    }

    #[track_caller]
    fn is_online(&mut self) {
        for what in ["new4", "new6", "udp4", "udp6", "self"] {
            assert!(self.can(what), "{what} is cut");
        }
    }

    #[track_caller]
    fn is_cut(&mut self) {
        for what in ["new4", "new6", "udp4", "udp6"] {
            assert!(!self.can(what), "{what} works");
        }
        assert!(self.can("self"), "it cannot reach this PC itself");
    }
}

impl Drop for Talker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Resolver;

impl AppResolver for Resolver {
    fn resolve(&mut self, pid: Pid) -> AppInfo {
        let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) else {
            return AppInfo::unknown();
        };
        let exe = exe.to_string_lossy();
        let path = match exe.trim_end_matches(" (deleted)") {
            // Runs from another file than the app has, as an AppImage does.
            mounted if mounted.ends_with("/mounted") => APPIMAGE,
            path => path,
        };
        AppInfo {
            app: AppId(path.to_owned()),
            name: String::new(),
        }
    }
}

/// What the limiter warned about. It goes on without what is missing, and a
/// test must not.
static WARNINGS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct Warnings;

impl Write for Warnings {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        WARNINGS.lock().unwrap().extend(text);
        Ok(text.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[track_caller]
fn no_warnings() {
    let said = std::mem::take(&mut *WARNINGS.lock().unwrap());
    assert!(said.is_empty(), "{}", String::from_utf8_lossy(&said));
}

fn limiter() -> LinuxLimiter {
    static LISTEN: Once = Once::new();
    LISTEN.call_once(|| {
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing_subscriber::filter::LevelFilter::WARN)
            .with_writer(|| Warnings)
            .init();
    });
    LinuxLimiter::with_group(GROUP, Box::new(Resolver))
}

/// Copies of this program, and the end of all limits when it is dropped.
struct Programs(PathBuf);

impl Programs {
    fn new() -> Self {
        let _ = fs::remove_dir_all(PINS);
        let folder = std::env::temp_dir().join(format!("sluice-limit-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn copy(&self, name: &str) -> PathBuf {
        let to = self.0.join(name);
        fs::copy(std::env::current_exe().unwrap(), &to).unwrap();
        to
    }
}

impl Drop for Programs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(PINS);
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "needs root; CI runs it with --ignored"]
fn a_blocked_program_is_cut_off_and_others_are_not() {
    let net = Net::new();
    net.serve(|ready| {
        for at in there(TCP_PORT) {
            let listener = TcpListener::bind(at).unwrap();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    std::thread::spawn(|| echo(stream.unwrap()));
                }
            });
        }
        for at in there(UDP_PORT) {
            let socket = UdpSocket::bind(at).unwrap();
            std::thread::spawn(move || {
                while let Ok((_, from)) = socket.recv_from(&mut [0]) {
                    let _ = socket.send_to(&[1], from);
                }
            });
        }
        ready.send(()).unwrap();
    });
    let programs = Programs::new();
    let (path, other) = (programs.copy("blocked"), programs.copy("other"));
    let app = AppId(path.to_string_lossy().into_owned());
    let mut blocked = Talker::start(&path);
    let mut free = Talker::start(&other);
    let mut mounted = Talker::start(&programs.copy("mounted"));
    for talker in [&mut blocked, &mut free, &mut mounted] {
        assert!(talker.can("open"));
        talker.is_online();
    }

    println!("-- a block");
    let mut limits = limiter();
    assert!(!Path::new(PINS).exists(), "loaded without a limit");
    limits.set_block(&app, true).unwrap();
    assert!(!blocked.can("open"), "the open connection still works");
    blocked.is_cut();
    assert!(free.can("open"));
    free.is_online();

    println!("-- an update of the blocked program");
    fs::rename(programs.copy("update"), &path).unwrap();
    std::thread::sleep(Duration::from_millis(2500));
    blocked.is_cut();
    let mut updated = Talker::start(&path);
    updated.is_cut();

    println!("-- an app that runs from another file");
    let appimage = AppId(APPIMAGE.into());
    limits.set_block(&appimage, true).unwrap();
    assert!(!mounted.can("open"));
    mounted.is_cut();
    free.is_online();

    println!("-- without the service, and with the next one");
    let held = [&appimage, &app].map(|app| Applied {
        app: app.clone(),
        blocked: true,
        up_bps: None,
    });
    drop(limits);
    updated.is_cut();
    let mut limits = limiter();
    assert_eq!(limits.applied(true).unwrap(), held);
    assert_eq!(limits.owned().unwrap().len(), 2);
    limits.set_block(&app, false).unwrap();
    updated.is_online();
    mounted.is_cut();

    println!("-- everything cut off");
    limits.set_lockdown(true).unwrap();
    assert_eq!(limits.lockdown_state().unwrap(), Lockdown::On);
    assert!(!free.can("open"));
    free.is_cut();
    drop(limits);
    updated.is_cut();
    lift_lockdown(GROUP).unwrap();
    free.is_online();
    mounted.is_cut();

    println!("-- the end of the last limit");
    let mut limits = limiter();
    assert_eq!(limits.lockdown_state().unwrap(), Lockdown::Off);
    limits.remove(&appimage).unwrap();
    mounted.is_online();
    assert!(!Path::new(PINS).exists(), "still loaded without a limit");
    assert!(limits.problems(true).block.is_none());
    no_warnings();
}

/// Megabits a second that leave for the other namespace, over 5 seconds.
fn measured() -> f64 {
    let sent = || {
        let read = |what| {
            let path = format!("/sys/class/net/{LINK}/statistics/tx_{what}");
            let count: f64 = fs::read_to_string(path).unwrap().trim().parse().unwrap();
            count
        };
        // Without the Ethernet header, which a cap does not count.
        (Instant::now(), read("bytes") - 14.0 * read("packets"))
    };
    let (from, before) = sent();
    std::thread::sleep(Duration::from_secs(5));
    let (to, after) = sent();
    (after - before) * 8.0 / 1e6 / (to - from).as_secs_f64()
}

#[track_caller]
fn holds(what: &str, mbps: f64) {
    // A new cap needs a moment to settle.
    std::thread::sleep(Duration::from_secs(3));
    let got = measured();
    println!("{what}: {got:.2} of {mbps} Mbps");
    assert!((got / mbps - 1.0).abs() <= 0.1, "{what}: {got:.2} Mbps");
}

#[test]
#[ignore = "needs root; CI runs it with --ignored"]
fn a_cap_holds_and_can_be_lifted() {
    let net = Net::new();
    // As far away as a server on the internet.
    let netem = format!("-n {NAMESPACE} qdisc add dev eth0 root netem delay 20ms");
    let done = Command::new("tc").args(netem.split(' ')).status().unwrap();
    assert!(done.success());
    net.serve(|ready| {
        let listener = TcpListener::bind(there(SINK_PORT)[0]).unwrap();
        let _udp = UdpSocket::bind(there(SINK_PORT)[0]).unwrap();
        let echoes = TcpListener::bind(there(TCP_PORT)[0]).unwrap();
        std::thread::spawn(move || {
            for stream in echoes.incoming() {
                std::thread::spawn(|| echo(stream.unwrap()));
            }
        });
        ready.send(()).unwrap();
        for stream in listener.incoming() {
            std::thread::spawn(|| std::io::copy(&mut stream.unwrap(), &mut std::io::sink()));
        }
    });
    let programs = Programs::new();
    let path = programs.copy("capped");
    let app = AppId(path.to_string_lossy().into_owned());
    let mbps = |rate: u64| Some(rate * 125_000);
    let mut limits = limiter();

    let mut running = Talker::start(&path);
    assert!(running.can("upload4"));
    limits.set_cap(&app, mbps(5)).unwrap();
    holds("4 open connections", 5.0);
    limits.set_cap(&app, mbps(1)).unwrap();
    holds("a lower cap", 1.0);
    // By the next service, which did not slow them down itself.
    drop(limits);
    let mut limits = limiter();
    let held = Applied {
        app: app.clone(),
        blocked: false,
        up_bps: mbps(1),
    };
    assert_eq!(limits.applied(true).unwrap(), [held]);
    limits.set_cap(&app, None).unwrap();
    assert!(!Path::new(PINS).exists(), "still loaded without a limit");
    std::thread::sleep(Duration::from_secs(2));
    let free = measured();
    println!("without a cap: {free:.2} Mbps");
    assert!(free > 50.0, "still slow after the cap: {free:.2} Mbps");
    drop(running);

    limits.set_cap(&app, mbps(20)).unwrap();
    let mut new = Talker::start(&path);
    assert!(new.can("upload1"));
    holds("a new connection", 20.0);
    drop(new);
    let mut udp = Talker::start(&path);
    assert!(udp.can("upload udp"));
    holds("UDP", 20.0);
    // Both kinds hold for one app.
    limits.set_block(&app, true).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let blocked = measured();
    assert!(blocked < 0.01, "a block lets {blocked:.2} Mbps through");
    limits.set_block(&app, false).unwrap();
    holds("UDP after a block", 20.0);
    no_warnings();
}
