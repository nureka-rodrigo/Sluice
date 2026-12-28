//! The kernel part (`bpf/limit.bpf.c`): loading it, keeping it in place and
//! talking to it.

use std::collections::{BTreeSet, HashMap as Map, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use aya::maps::{Array, HashMap, Map as BpfMap, MapData};
use aya::programs::links::FdLink;
use aya::programs::{CgroupAttachMode, CgroupSkb, CgroupSock, CgroupSockAddr, Iter, ProgramError};
use aya::{Btf, Ebpf, Pod};
use sluice_core::{limitable, AppId, Error, Result};

/// What clang made of `bpf/limit.bpf.c`.
static PROGRAM: &[u8] = aya::include_bytes_aligned!(concat!(env!("OUT_DIR"), "/limit.bpf.o"));

/// The cgroup that every process is in.
const ROOT_CGROUP: &str = "/sys/fs/cgroup";
/// Only there with cgroup v2.
const CGROUP_V2: &str = "/sys/fs/cgroup/cgroup.controllers";
const PINS: &str = "/sys/fs/bpf";

const BLOCKED: u32 = 1;
const MAX_PATH_BYTES: usize = 4096;

/// `struct program` of the kernel part. No padding: it is a map key.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Program {
    device: u32,
    generation: u32,
    inode: u64,
}

/// `struct app`.
#[repr(C)]
#[derive(Clone, Copy)]
struct App {
    flags: u32,
    length: u32,
    path: [u8; MAX_PATH_BYTES],
}

const _: () = assert!(size_of::<Program>() == 16);
const _: () = assert!(size_of::<App>() == 8 + MAX_PATH_BYTES);

// SAFETY: a `#[repr(C)]` structure of plain integers without padding.
unsafe impl Pod for Program {}
// SAFETY: as above.
unsafe impl Pod for App {}

impl App {
    fn new(path: &str) -> Result<Self> {
        let mut app = Self {
            flags: BLOCKED,
            length: 0,
            path: [0; MAX_PATH_BYTES],
        };
        app.path
            .get_mut(..path.len())
            .ok_or_else(|| Error::Backend("the path is too long".to_owned()))?
            .copy_from_slice(path.as_bytes());
        app.length = path.len() as u32;
        Ok(app)
    }

    fn path(&self) -> String {
        let bytes = self.path.get(..self.length as usize).unwrap_or_default();
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// What is limited.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub blocked: BTreeSet<String>,
    pub lockdown: bool,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.blocked.is_empty() && !self.lockdown
    }
}

/// The folder of the pinned programs and rules, which hold for as long as
/// they are in it.
#[derive(Debug, Clone)]
pub struct Pins {
    folder: PathBuf,
}

impl Pins {
    pub fn new(name: &str) -> Self {
        Self {
            folder: Path::new(PINS).join(name),
        }
    }

    fn current(&self) -> PathBuf {
        self.folder.join("current")
    }

    /// Where new ones are put together before the old ones go.
    fn next(&self) -> PathBuf {
        self.folder.join("next")
    }

    pub fn in_place(&self) -> bool {
        self.current().join("sending").exists()
    }

    /// The rules in force, from this service or an earlier one.
    pub fn read(&self) -> Result<Rules> {
        // Only that one is left if it stopped in the middle of a change.
        if !self.in_place() && self.next().join("sending").exists() {
            let _ = fs::remove_dir_all(self.current());
            fs::rename(self.next(), self.current()).map_err(|e| failed("read the rules", &e))?;
        }
        if !self.in_place() {
            return Ok(Rules::default());
        }
        let apps: HashMap<_, u32, App> =
            HashMap::try_from(self.map("apps")?).map_err(|e| failed("read the rules", &e))?;
        let mut rules = Rules {
            blocked: BTreeSet::new(),
            lockdown: is_on(&self.lockdown()?)?,
        };
        for entry in apps.iter() {
            let (_, app) = entry.map_err(|e| failed("read the rules", &e))?;
            rules.blocked.insert(app.path());
        }
        Ok(rules)
    }

    fn map(&self, name: &str) -> Result<BpfMap> {
        MapData::from_pin(self.current().join(name))
            .and_then(BpfMap::from_map_data)
            .map_err(|e| failed("open the rules", &e))
    }

    /// Empties the current rules. The kernel lets go of a program some time
    /// after its pin is gone, and until then it would still cut apps off.
    fn empty(&self) -> Result<()> {
        self.end_lockdown()?;
        let wrong = |e| failed("empty the rules", &e);
        let mut files: HashMap<_, Program, u32> =
            HashMap::try_from(self.map("files")?).map_err(wrong)?;
        let blocked: Vec<Program> = files
            .keys()
            .map(|k| k.map_err(wrong))
            .collect::<Result<_>>()?;
        for file in blocked {
            files.remove(&file).map_err(wrong)?;
        }
        Ok(())
    }

    /// Takes the current rules away. Failing to empty them only means that
    /// they end a moment later.
    fn remove_current(&self) {
        if self.in_place() {
            if let Err(e) = self.empty() {
                tracing::debug!(error = %e, "the old limits end a moment later");
            }
        }
        let _ = fs::remove_dir_all(self.current());
    }

    fn lockdown(&self) -> Result<Array<MapData, u32>> {
        Array::try_from(self.map("lockdown")?).map_err(|e| failed("open the rules", &e))
    }

    /// Ends a lockdown and nothing else.
    pub fn end_lockdown(&self) -> Result<()> {
        if !self.in_place() {
            return Ok(());
        }
        self.lockdown()?
            .set(0, 0, 0)
            .map_err(|e| failed("lift the lockdown", &e))
    }

    /// Lifts everything.
    pub fn remove(&self) -> Result<()> {
        self.remove_current();
        match fs::remove_dir_all(&self.folder) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(failed("remove the rules", &e))
            }
            _ => Ok(()),
        }
    }
}

fn is_on<T: std::borrow::Borrow<MapData>>(lockdown: &Array<T, u32>) -> Result<bool> {
    let on = lockdown
        .get(&0, 0)
        .map_err(|e| failed("read the lockdown", &e))?;
    Ok(on != 0)
}

/// The loaded kernel part.
pub struct Kernel {
    ebpf: Ebpf,
    /// The files that are blocked.
    written: HashSet<Program>,
}

impl Kernel {
    /// Loads it, without any effect yet. Needs root.
    pub fn load() -> Result<Self> {
        if !Path::new(CGROUP_V2).exists() {
            return Err(Error::Backend("this system has no cgroup v2".to_owned()));
        }
        let btf = Btf::from_sys_fs().map_err(|e| failed("read the kernel's description", &e))?;
        let mut ebpf = Ebpf::load(PROGRAM).map_err(|e| failed("load the limiter", &e))?;
        for (name, kind) in [
            ("processes", "task"),
            ("own_files", "task_file"),
            ("open_sockets", "task_file"),
        ] {
            let program: &mut Iter = program(&mut ebpf, name)?;
            program.load(kind, &btf).map_err(|e| failed(name, &e))?;
        }
        program::<CgroupSock>(&mut ebpf, "made")?
            .load()
            .map_err(|e| failed("made", &e))?;
        for name in ["connect4", "connect6"] {
            program::<CgroupSockAddr>(&mut ebpf, name)?
                .load()
                .map_err(|e| failed(name, &e))?;
        }
        for name in ["sending", "receiving"] {
            program::<CgroupSkb>(&mut ebpf, name)?
                .load()
                .map_err(|e| failed(name, &e))?;
        }
        Ok(Self {
            ebpf,
            written: HashSet::new(),
        })
    }

    /// Puts it in force in place of what is pinned. The old rules hold until
    /// the new ones do.
    pub fn install(&mut self, pins: &Pins) -> Result<()> {
        let next = pins.next();
        let _ = fs::remove_dir_all(&next);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&next)
            .map_err(|e| failed("make a folder in /sys/fs/bpf", &e))?;
        let done = self.pin_to(&next).and_then(|()| {
            // Only now, as no socket may be made between the two.
            self.run("open_sockets")?;
            pins.remove_current();
            fs::rename(&next, pins.current()).map_err(|e| failed("keep the rules", &e))
        });
        if done.is_err() {
            let _ = fs::remove_dir_all(&next);
        }
        done
    }

    fn pin_to(&mut self, folder: &Path) -> Result<()> {
        for (name, file) in [
            ("APPS", "apps"),
            ("FILES", "files"),
            ("LOCKDOWN", "lockdown"),
        ] {
            map(&mut self.ebpf, name)?
                .pin(folder.join(file))
                .map_err(|e| failed("keep the rules", &e))?;
        }
        let cgroup = File::open(ROOT_CGROUP).map_err(|e| failed("open the root cgroup", &e))?;
        // Others can add programs of their own to the cgroup all the same.
        let mode = CgroupAttachMode::Single;
        let ebpf = &mut self.ebpf;
        let mut links: Vec<(&str, FdLink)> = Vec::new();
        {
            let made: &mut CgroupSock = program(ebpf, "made")?;
            let link = made
                .attach(&cgroup, mode)
                .and_then(|id| made.take_link(id))
                .map_err(|e| failed("made", &e))?;
            links.push(("made", link.try_into().map_err(|e| failed("made", &e))?));
        }
        for name in ["connect4", "connect6"] {
            let connect: &mut CgroupSockAddr = program(ebpf, name)?;
            let link = connect
                .attach(&cgroup, mode)
                .and_then(|id| connect.take_link(id))
                .map_err(|e| failed(name, &e))?;
            links.push((name, link.try_into().map_err(|e| failed(name, &e))?));
        }
        for (name, kind) in [
            ("receiving", aya::programs::CgroupSkbAttachType::Ingress),
            ("sending", aya::programs::CgroupSkbAttachType::Egress),
        ] {
            let packets: &mut CgroupSkb = program(ebpf, name)?;
            let link = packets
                .attach(&cgroup, kind, mode)
                .and_then(|id| packets.take_link(id))
                .map_err(|e| failed(name, &e))?;
            links.push((name, link.try_into().map_err(|e| failed(name, &e))?));
        }
        // The pin alone holds each in place from here on, so that removing the
        // folder lifts them.
        for (name, link) in links {
            link.pin(folder.join(name)).map_err(|e| failed(name, &e))?;
        }
        Ok(())
    }

    /// The names of the apps, for a service that starts later.
    pub fn write_apps(&mut self, blocked: &BTreeSet<String>) -> Result<()> {
        let wrong = |e| failed("write the rules", &e);
        let mut free: Vec<u32> = (0..1024).rev().collect();
        let mut there = HashSet::new();
        let mut gone = Vec::new();
        let mut apps: HashMap<_, u32, App> =
            HashMap::try_from(map(&mut self.ebpf, "APPS")?).map_err(wrong)?;
        for entry in apps.iter() {
            let (slot, app) = entry.map_err(wrong)?;
            let path = app.path();
            if blocked.contains(&path) && there.insert(path) {
                free.retain(|s| *s != slot);
            } else {
                gone.push(slot);
            }
        }
        for slot in gone {
            apps.remove(&slot).map_err(wrong)?;
        }
        for path in blocked.iter().filter(|path| !there.contains(*path)) {
            let slot = free
                .pop()
                .ok_or_else(|| Error::Backend("too many apps are limited".to_owned()))?;
            apps.insert(slot, App::new(path)?, 0).map_err(wrong)?;
        }
        Ok(())
    }

    /// Blocks these files and no others.
    pub fn write_files(&mut self, blocked: HashSet<Program>) -> Result<()> {
        let wrong = |e| failed("write the rules", &e);
        let mut files: HashMap<_, Program, u32> =
            HashMap::try_from(map(&mut self.ebpf, "FILES")?).map_err(wrong)?;
        for file in blocked.difference(&self.written) {
            files.insert(file, BLOCKED, 0).map_err(wrong)?;
        }
        for file in self.written.difference(&blocked) {
            // It may be gone already, which is as good.
            let _ = files.remove(file);
        }
        self.written = blocked;
        Ok(())
    }

    pub fn set_lockdown(&mut self, on: bool) -> Result<()> {
        Array::try_from(map(&mut self.ebpf, "LOCKDOWN")?)
            .and_then(|mut lockdown| lockdown.set(0, u32::from(on), 0))
            .map_err(|e| failed("write the lockdown", &e))
    }

    pub fn is_locked_down(&mut self) -> Result<bool> {
        let lockdown = Array::try_from(map(&mut self.ebpf, "LOCKDOWN")?);
        is_on(&lockdown.map_err(|e| failed("read the lockdown", &e))?)
    }

    /// Every process, and the file of the program it runs.
    pub fn processes(&mut self) -> Result<HashSet<(u32, Program)>> {
        Ok(records(&self.run("processes")?).collect())
    }

    /// The files at `paths`. One that is missing, or is another program that
    /// must not be limited, is left out.
    pub fn files_at<'a>(
        &mut self,
        paths: impl Iterator<Item = &'a str>,
    ) -> Result<Map<String, Program>> {
        let open: Vec<(File, &str)> = paths
            .filter_map(|path| Some((open_program(path)?, path)))
            .collect();
        if open.is_empty() {
            return Ok(Map::new());
        }
        let own: Map<u32, Program> = records(&self.run("own_files")?).collect();
        Ok(open
            .iter()
            .filter_map(|(file, path)| {
                let program = own.get(&u32::try_from(file.as_raw_fd()).ok()?)?;
                Some(((*path).to_owned(), *program))
            })
            .collect())
    }

    /// Runs an iterator and returns what it wrote.
    fn run(&mut self, name: &str) -> Result<Vec<u8>> {
        let iter: &mut Iter = program(&mut self.ebpf, name)?;
        let link = iter
            .attach()
            .and_then(|id| iter.take_link(id))
            .map_err(|e| failed(name, &e))?;
        let mut out = Vec::new();
        link.into_file()
            .map_err(|e| failed(name, &e))?
            .read_to_end(&mut out)
            .map_err(|e| failed(name, &e))?;
        Ok(out)
    }
}

/// `struct record`s as they come out of an iterator.
fn records(bytes: &[u8]) -> impl Iterator<Item = (u32, Program)> + '_ {
    let word = |r: &[u8], at: usize| u32::from_ne_bytes([r[at], r[at + 1], r[at + 2], r[at + 3]]);
    bytes.as_chunks::<24>().0.iter().map(move |r| {
        let program = Program {
            device: word(r, 8),
            generation: word(r, 12),
            inode: u64::from_ne_bytes([r[16], r[17], r[18], r[19], r[20], r[21], r[22], r[23]]),
        };
        (word(r, 0), program)
    })
}

/// Opened only to be looked at, so nothing at `path` can make this wait.
fn open_program(path: &str) -> Option<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH)
        .open(path)
        .ok()?;
    // Where it really is: a link could lead to a program the system needs.
    let real = fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()?;
    let fine =
        file.metadata().ok()?.is_file() && limitable(&AppId(real.to_string_lossy().into_owned()));
    fine.then_some(file)
}

fn program<'a, P>(ebpf: &'a mut Ebpf, name: &str) -> Result<&'a mut P>
where
    &'a mut P: TryFrom<&'a mut aya::programs::Program, Error = ProgramError>,
{
    ebpf.program_mut(name)
        .ok_or_else(|| Error::Backend(format!("the limiter has no {name}")))?
        .try_into()
        .map_err(|e| failed(name, &e))
}

fn map<'a>(ebpf: &'a mut Ebpf, name: &str) -> Result<&'a mut BpfMap> {
    ebpf.map_mut(name)
        .ok_or_else(|| Error::Backend(format!("the limiter has no {name}")))
}

/// An error with all its causes.
fn failed(what: &str, e: &dyn std::error::Error) -> Error {
    let mut text = format!("{what}: {e}");
    let mut cause = e.source();
    while let Some(e) = cause {
        text.push_str(": ");
        text.push_str(&e.to_string());
        cause = e.source();
    }
    Error::Backend(text)
}
