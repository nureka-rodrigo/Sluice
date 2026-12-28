//! Two programs that talk to another network namespace, with one of them
//! blocked by the real limiter. Needs root, changes the network setup of the
//! machine and cuts it off for some seconds, so it is ignored by default. CI
//! runs it with `--ignored`.

#![cfg(target_os = "linux")]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use sluice_core::{AppId, AppInfo, AppResolver, Applied, Limiter, Lockdown, Pid};
use sluice_limit_linux::{lift_lockdown, LinuxLimiter};

const NAMESPACE: &str = "sluice-limit";
const LINK: &str = "sluice-l0";
const HERE: [&str; 2] = ["10.213.78.1/24", "fd21:4::1/64"];
const THERE: [&str; 2] = ["10.213.78.2/24", "fd21:4::2/64"];
const TCP_PORT: u16 = 7001;
const UDP_PORT: u16 = 7002;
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

fn limiter() -> LinuxLimiter {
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
}
