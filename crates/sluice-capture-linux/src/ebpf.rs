//! The capture itself: loads the kernel part (`bpf/sluice.bpf.c`) and reads
//! what it counted.

use std::collections::HashSet;
use std::fs::File;
use std::net::{IpAddr, Ipv6Addr};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aya::maps::{Array, HashMap, Map, MapData, RingBuf};
use aya::programs::{
    CgroupAttachMode, CgroupSkb, CgroupSkbAttachType, FEntry, FExit, ProgramError,
};
use aya::{Btf, Ebpf, Pod};
use sluice_core::{
    canonical, AppResolver, ByteDelta, Capture, ConnectionSource, Direction, Error, FlowDelta,
    FlowKey, NameCache, Pid, Protocol, Result, TableRow,
};

use crate::counters::{moved, Counters};
use crate::dns::read_answer;
use crate::process::ProcAppResolver;
use crate::tables::TableReader;

/// What clang made of `bpf/sluice.bpf.c`.
static PROGRAM: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/sluice.bpf.o"));

/// The cgroup that every process is in.
const ROOT_CGROUP: &str = "/sys/fs/cgroup";
/// Only there with cgroup v2.
const CGROUP_V2: &str = "/sys/fs/cgroup/cgroup.controllers";

/// How often the thread that waits for events looks whether it should stop.
const EVENT_WAIT_MS: libc::c_int = 500;

const IPPROTO_TCP: u32 = 6;

/// `struct flow` of the kernel part. No padding: it is a map key.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Flow {
    pid: u32,
    remote: [u8; 16],
    local_port: u16,
    remote_port: u16,
    protocol: u32,
}

/// `struct moved`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Moved {
    down: u64,
    up: u64,
}

/// `struct process`.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Process {
    tcp: Moved,
    udp: Moved,
}

const _: () = assert!(size_of::<Flow>() == 28);
const _: () = assert!(size_of::<Process>() == 32);

// SAFETY: `#[repr(C)]` structures of plain integers without padding.
unsafe impl Pod for Flow {}
// SAFETY: as above.
unsafe impl Pod for Moved {}
// SAFETY: as above.
unsafe impl Pod for Process {}

type Names = Arc<Mutex<NameCache>>;

fn lock(names: &Names) -> MutexGuard<'_, NameCache> {
    names.lock().unwrap_or_else(|e| e.into_inner())
}

/// eBPF-based per-process byte counter. Dropping it removes the hooks.
pub struct EbpfCapture {
    /// Holds the hooks in place.
    _ebpf: Ebpf,
    processes: HashMap<MapData, u32, Process>,
    counters: Counters<u32, Process>,
    /// Taken by [`EbpfCapture::connection_source`].
    connections: Option<EbpfConnections>,
    resolver: ProcAppResolver,
    stop: Arc<AtomicBool>,
    events: Option<JoinHandle<()>>,
}

impl EbpfCapture {
    /// Loads the kernel part and starts to count. Needs root.
    pub fn new() -> Result<Self> {
        let btf = Btf::from_sys_fs().map_err(|e| {
            Error::Backend(format!(
                "this kernel does not describe itself (no BTF: {e}). Sluice needs Linux 5.15 or newer"
            ))
        })?;
        // Reads the names of apps now, not while the first program that has
        // traffic is about to exit.
        let mut resolver = ProcAppResolver::default();
        resolver.resolve(std::process::id());
        let mut ebpf = Ebpf::load(PROGRAM).map_err(|e| {
            Error::Backend(format!(
                "could not load the traffic counter ({}). sluiced must run as root",
                chain(&e)
            ))
        })?;
        for (program, function) in [
            ("tcp_sent", "tcp_sendmsg"),
            ("tcp_received", "tcp_cleanup_rbuf"),
        ] {
            hook(&mut ebpf, program, function, &btf).map_err(|e| {
                Error::Backend(format!(
                    "could not count TCP traffic at {function} ({})",
                    chain(&e)
                ))
            })?;
        }
        // UDP over IPv6 is missing on a kernel that has IPv6 left out.
        for (program, function) in [
            ("udp_sent", "udp_sendmsg"),
            ("udp6_sent", "udpv6_sendmsg"),
            ("udp_received", "skb_consume_udp"),
        ] {
            if let Err(e) = hook(&mut ebpf, program, function, &btf) {
                tracing::warn!(
                    function,
                    error = chain(&e),
                    "some UDP traffic will not be counted"
                );
            }
        }
        // Not on kernels from 6.5, which use tcp_sendmsg for this.
        if let Err(e) = hook(&mut ebpf, "tcp_sent_page", "tcp_sendpage", &btf) {
            tracing::debug!(error = chain(&e), "no tcp_sendpage on this kernel");
        }
        if let Err(e) = watch_dns(&mut ebpf) {
            tracing::warn!(error = e, "connections will have no host names");
        }

        let names = Names::default();
        let stop = Arc::new(AtomicBool::new(false));
        let events = {
            let ring = RingBuf::try_from(take(&mut ebpf, "EVENTS")?).map_err(map_error)?;
            let (resolver, names, stop) = (resolver.clone(), Arc::clone(&names), Arc::clone(&stop));
            std::thread::Builder::new()
                .name("sluice-events".to_owned())
                .spawn(move || follow(ring, resolver, &names, &stop))
                .map_err(|e| Error::Backend(format!("could not start a thread: {e}")))?
        };
        let connections = EbpfConnections {
            flows: HashMap::try_from(take(&mut ebpf, "FLOWS")?).map_err(map_error)?,
            untracked: Array::try_from(take(&mut ebpf, "UNTRACKED")?).map_err(map_error)?,
            untracked_before: 0,
            counters: Counters::default(),
            tables: TableReader::default(),
            names,
        };
        Ok(Self {
            processes: HashMap::try_from(take(&mut ebpf, "PROCESSES")?).map_err(map_error)?,
            _ebpf: ebpf,
            counters: Counters::default(),
            connections: Some(connections),
            resolver,
            stop,
            events: Some(events),
        })
    }

    /// The per-flow detail of this capture, once. It sees nothing new after
    /// the capture is dropped.
    pub fn connection_source(&mut self) -> Option<EbpfConnections> {
        self.connections.take()
    }

    /// A resolver that also knows the processes that have exited since they
    /// had traffic.
    pub fn resolver(&self) -> ProcAppResolver {
        self.resolver.clone()
    }
}

impl Capture for EbpfCapture {
    fn drain(&mut self, out: &mut Vec<ByteDelta>) -> Result<()> {
        let now = Instant::now();
        for entry in self.processes.iter() {
            let (pid, total) = entry.map_err(map_error)?;
            let Some(before) = self.counters.read(pid, total, now) else {
                continue;
            };
            for (protocol, before, total) in [
                (Protocol::Tcp, before.tcp, total.tcp),
                (Protocol::Udp, before.udp, total.udp),
            ] {
                for (direction, bytes) in [
                    (Direction::Down, moved(before.down, total.down)),
                    (Direction::Up, moved(before.up, total.up)),
                ] {
                    if bytes > 0 {
                        out.push(ByteDelta {
                            pid,
                            direction,
                            protocol,
                            bytes,
                        });
                    }
                }
            }
        }
        for pid in self.counters.take_idle(now) {
            // It may be gone already, which is as good.
            let _ = self.processes.remove(&pid);
            self.resolver.forget(pid);
        }
        Ok(())
    }
}

impl Drop for EbpfCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(events) = self.events.take() {
            let _ = events.join();
        }
    }
}

/// Per-flow byte counts, sockets and host names, as a [`ConnectionSource`].
pub struct EbpfConnections {
    flows: HashMap<MapData, Flow, Moved>,
    untracked: Array<MapData, u64>,
    untracked_before: u64,
    counters: Counters<Flow, Moved>,
    tables: TableReader,
    names: Names,
}

impl ConnectionSource for EbpfConnections {
    fn drain_flows(&mut self, out: &mut Vec<FlowDelta>) -> Result<u32> {
        let now = Instant::now();
        for entry in self.flows.iter() {
            let (flow, total) = entry.map_err(map_error)?;
            let Some(before) = self.counters.read(flow, total, now) else {
                continue;
            };
            out.push(FlowDelta {
                key: FlowKey {
                    pid: flow.pid,
                    protocol: if flow.protocol == IPPROTO_TCP {
                        Protocol::Tcp
                    } else {
                        Protocol::Udp
                    },
                    local_port: flow.local_port,
                    remote_ip: canonical(IpAddr::V6(Ipv6Addr::from(flow.remote))),
                    remote_port: flow.remote_port,
                },
                down: moved(before.down, total.down),
                up: moved(before.up, total.up),
            });
        }
        for flow in self.counters.take_idle(now) {
            let _ = self.flows.remove(&flow);
        }
        let untracked = self.untracked.get(&0, 0).map_err(map_error)?;
        let new = moved(self.untracked_before, untracked);
        self.untracked_before = untracked;
        Ok(u32::try_from(new).unwrap_or(u32::MAX))
    }

    fn table(&mut self, out: &mut Vec<TableRow>) -> Result<()> {
        self.tables.read(out)
    }

    fn host_name(&self, pid: Pid, ip: IpAddr) -> Option<String> {
        lock(&self.names).get(pid, ip).map(str::to_owned)
    }

    fn expire_names(&mut self, live: &HashSet<IpAddr>) {
        lock(&self.names).expire(Instant::now(), live);
    }
}

fn hook(
    ebpf: &mut Ebpf,
    program: &str,
    function: &str,
    btf: &Btf,
) -> std::result::Result<(), ProgramError> {
    let program = ebpf
        .program_mut(program)
        .expect("the kernel part has this program");
    // Which of the two it is says the section it is in.
    if let Ok(entry) = <&mut FEntry>::try_from(&mut *program) {
        entry.load(function, btf)?;
        entry.attach()?;
    } else {
        let exit = <&mut FExit>::try_from(program)?;
        exit.load(function, btf)?;
        exit.attach()?;
    }
    Ok(())
}

fn watch_dns(ebpf: &mut Ebpf) -> std::result::Result<(), String> {
    if !std::path::Path::new(CGROUP_V2).exists() {
        return Err("this system does not use cgroup v2".to_owned());
    }
    let cgroup = File::open(ROOT_CGROUP).map_err(|e| e.to_string())?;
    let program: &mut CgroupSkb = ebpf
        .program_mut("dns_answers")
        .expect("the kernel part has this program")
        .try_into()
        .map_err(|e: ProgramError| chain(&e))?;
    program.load().map_err(|e| chain(&e))?;
    program
        .attach(
            cgroup,
            CgroupSkbAttachType::Ingress,
            // No flags, as the kernel refuses any here. It always attaches
            // these beside the programs that others have there.
            CgroupAttachMode::Single,
        )
        .map_err(|e| chain(&e))?;
    Ok(())
}

fn take(ebpf: &mut Ebpf, name: &str) -> Result<Map> {
    ebpf.take_map(name)
        .ok_or_else(|| Error::Backend(format!("the traffic counter has no {name}")))
}

fn map_error(e: aya::maps::MapError) -> Error {
    Error::Backend(format!(
        "could not read the traffic counter ({})",
        chain(&e)
    ))
}

/// An error with what caused it, which is where the kernel's reason is.
fn chain(e: &dyn std::error::Error) -> String {
    let mut text = e.to_string();
    let mut cause = e.source();
    while let Some(e) = cause {
        text.push_str(": ");
        text.push_str(&e.to_string());
        cause = e.source();
    }
    text
}

/// Handles events as they come, until told to stop.
fn follow(
    mut ring: RingBuf<MapData>,
    mut resolver: ProcAppResolver,
    names: &Names,
    stop: &AtomicBool,
) {
    while !stop.load(Ordering::Relaxed) {
        let mut wait = libc::pollfd {
            fd: ring.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `wait` is one valid `pollfd`, and its descriptor stays open
        // as long as `ring`.
        let ready = unsafe { libc::poll(&mut wait, 1, EVENT_WAIT_MS) };
        if ready < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            // Not again at once, whatever it is.
            std::thread::sleep(Duration::from_millis(500));
        }
        while let Some(event) = ring.next() {
            match read_event(&event) {
                // Its path is read now, as it may exit any moment.
                Some(Event::FirstTraffic(pid)) => {
                    resolver.resolve(pid);
                }
                Some(Event::DnsAnswer(pid, message)) => {
                    if let Some((name, addresses)) = read_answer(message) {
                        lock(names).insert(pid, &name, &addresses, Instant::now());
                    }
                }
                None => {}
            }
        }
    }
}

enum Event<'a> {
    FirstTraffic(Pid),
    DnsAnswer(Pid, &'a [u8]),
}

fn read_event(bytes: &[u8]) -> Option<Event<'_>> {
    let word = |at: usize| Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    match word(0)? {
        1 => Some(Event::FirstTraffic(word(4)?)),
        2 => {
            let length = usize::try_from(word(8)?).ok()?;
            Some(Event::DnsAnswer(word(4)?, bytes.get(12..12 + length)?))
        }
        _ => None,
    }
}
