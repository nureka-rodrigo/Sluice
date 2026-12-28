//! Which process has which socket, from `/proc/net` and `/proc/<pid>/fd`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::time::{Duration, Instant};

use sluice_core::{Error, Pid, Protocol, Result, TableRow};

use crate::procnet::{read_line, Socket};

const TABLES: [(&str, Protocol); 4] = [
    ("/proc/net/tcp", Protocol::Tcp),
    ("/proc/net/tcp6", Protocol::Tcp),
    ("/proc/net/udp", Protocol::Udp),
    ("/proc/net/udp6", Protocol::Udp),
];

/// Going through the open files of every process costs the most here, so it
/// is not done more often than this.
const SEARCH_EVERY: Duration = Duration::from_secs(2);
/// How long the owners found are trusted. Sockets can be handed on.
const OWNERS_FOR: Duration = Duration::from_secs(60);

/// Reads the tables, and remembers who has which socket.
#[derive(Default)]
pub struct TableReader {
    owners: HashMap<u64, Pid>,
    /// Sockets that no process was found for, so that they do not have every
    /// process searched again.
    unowned: HashSet<u64>,
    searched: Option<Instant>,
}

impl TableReader {
    /// Appends the sockets of this PC to `out`. One whose process is not known
    /// yet is left out until it is.
    pub fn read(&mut self, out: &mut Vec<TableRow>) -> Result<()> {
        let mut sockets = Vec::new();
        for (path, protocol) in TABLES {
            match fs::read_to_string(path) {
                Ok(text) => sockets.extend(
                    text.lines()
                        .filter_map(|line| read_line(protocol, line))
                        // One that is closing belongs to no process any more.
                        .filter(|socket| socket.inode != 0)
                        .map(|socket| (protocol, socket)),
                ),
                // Without IPv6 there are no tables for it.
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(Error::Backend(format!("could not read {path}: {e}"))),
            }
        }
        self.find_owners(&sockets);
        out.extend(sockets.iter().filter_map(|(protocol, socket)| {
            Some(TableRow {
                pid: *self.owners.get(&socket.inode)?,
                protocol: *protocol,
                local_port: socket.local_port,
                remote: socket.remote,
                state: socket.state,
            })
        }));
        Ok(())
    }

    fn find_owners(&mut self, sockets: &[(Protocol, Socket)]) {
        let since = self.searched.map(|at| at.elapsed());
        if since.is_some_and(|since| since < SEARCH_EVERY) {
            return;
        }
        let unknown =
            |inode: &u64| !self.owners.contains_key(inode) && !self.unowned.contains(inode);
        let stale = since.is_none_or(|since| since >= OWNERS_FOR);
        if !stale && !sockets.iter().any(|(_, s)| unknown(&s.inode)) {
            return;
        }
        self.owners = owners();
        self.unowned = sockets
            .iter()
            .map(|(_, s)| s.inode)
            .filter(|inode| !self.owners.contains_key(inode))
            .collect();
        self.searched = Some(Instant::now());
    }
}

/// The sockets every process has open. One that several have is put down to
/// the first of them, which is the one that started the others.
fn owners() -> HashMap<u64, Pid> {
    let mut owners = HashMap::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return owners;
    };
    let mut pids: Vec<Pid> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    pids.sort_unstable();
    for pid in pids {
        // Gone in the meantime, or not to be looked at.
        let Ok(files) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for file in files.flatten() {
            let Ok(target) = fs::read_link(file.path()) else {
                continue;
            };
            if let Some(inode) = target.to_str().and_then(socket_inode) {
                owners.entry(inode).or_insert(pid);
            }
        }
    }
    owners
}

/// The number in `socket:[48213]`.
fn socket_inode(target: &str) -> Option<u64> {
    target
        .strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn socket_links_are_read() {
        assert_eq!(socket_inode("socket:[48213]"), Some(48_213));
        assert_eq!(socket_inode("pipe:[48213]"), None);
        assert_eq!(socket_inode("/dev/null"), None);
    }

    #[test]
    fn finds_a_listener_of_this_process() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut rows = Vec::new();
        TableReader::default().read(&mut rows).unwrap();
        assert!(
            rows.iter()
                .any(|r| r.pid == std::process::id() && r.local_port == port && r.remote.is_none()),
            "{rows:?}"
        );
    }
}
