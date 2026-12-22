//! Settings that steer traffic and that malware likes to change: the DNS
//! servers set by hand, each user's proxy, and the hosts file. All of them are
//! read from this PC, nothing is asked of the network.

use sluice_store::AlertKind;

/// Longest hosts file read, in bytes.
const HOSTS_BYTES: u64 = 4 << 20;
/// With more lines than this the file is taken as one value: an ad blocker's
/// list would otherwise be kept line by line.
const HOSTS_LINES: usize = 5_000;

/// What one setting holds now.
#[derive(Debug, PartialEq, Eq)]
pub struct Look {
    pub kind: AlertKind,
    /// Whose it is: a user's id for the proxy, else empty.
    pub scope: String,
    pub values: Vec<String>,
}

/// The servers of a `NameServer` value, which separates them with spaces or
/// commas.
fn servers(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split([' ', ',', ';'])
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
}

/// What a user's proxy settings send traffic through.
fn proxy_values(enabled: bool, server: &str, script: &str) -> Vec<String> {
    let mut values = Vec::new();
    if enabled && !server.trim().is_empty() {
        values.push(format!("proxy server {}", server.trim()));
    }
    if !script.trim().is_empty() {
        values.push(format!("setup script {}", script.trim()));
    }
    values
}

/// The entries of a hosts file, without comments and odd spacing.
fn hosts_values(text: &str) -> Vec<String> {
    let lines: Vec<String> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let entry = line.split('#').next().unwrap_or_default();
            let words: Vec<&str> = entry.split_whitespace().collect();
            (words.len() > 1).then(|| words.join(" ").to_lowercase())
        })
        .collect();
    if lines.len() <= HOSTS_LINES {
        return lines;
    }
    // FNV-1a: the same file gives the same number in every build.
    let hash = lines
        .iter()
        .flat_map(|l| l.bytes().chain(*b"\n"))
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        });
    vec![format!("{} lines, version {hash:016x}", lines.len())]
}

/// Read them all. One that cannot be read is left out, so that it is not taken
/// as empty.
#[cfg(windows)]
pub fn read() -> Vec<Look> {
    use std::io::Read;

    use winreg::enums::{HKEY_LOCAL_MACHINE, HKEY_USERS};
    use winreg::RegKey;

    let mut looks = Vec::new();

    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut dns = Vec::new();
    let mut read_dns = false;
    for stack in ["Tcpip", "Tcpip6"] {
        let path = format!(r"SYSTEM\CurrentControlSet\Services\{stack}\Parameters\Interfaces");
        let Ok(interfaces) = machine.open_subkey(path) else {
            continue;
        };
        read_dns = true;
        for name in interfaces.enum_keys().flatten() {
            let value: Option<String> = interfaces
                .open_subkey(&name)
                .and_then(|key| key.get_value("NameServer"))
                .ok();
            dns.extend(value.iter().flat_map(|v| servers(v)));
        }
    }
    if read_dns {
        dns.sort();
        dns.dedup();
        looks.push(Look {
            kind: AlertKind::DnsChanged,
            scope: String::new(),
            values: dns,
        });
    }

    // The service runs as the system, so each signed-in user's own settings
    // are read from their part of the registry.
    let users = RegKey::predef(HKEY_USERS);
    for sid in users.enum_keys().flatten() {
        if !sid.starts_with("S-1-5-21-") || sid.ends_with("_Classes") {
            continue;
        }
        let path = format!(r"{sid}\Software\Microsoft\Windows\CurrentVersion\Internet Settings");
        let Ok(key) = users.open_subkey(path) else {
            continue;
        };
        let enabled = key.get_value::<u32, _>("ProxyEnable").unwrap_or(0) != 0;
        let server: String = key.get_value("ProxyServer").unwrap_or_default();
        let script: String = key.get_value("AutoConfigURL").unwrap_or_default();
        looks.push(Look {
            kind: AlertKind::ProxyChanged,
            values: proxy_values(enabled, &server, &script),
            scope: sid,
        });
    }

    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let hosts = std::path::PathBuf::from(windows).join(r"System32\drivers\etc\hosts");
    let text = match std::fs::File::open(hosts) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(HOSTS_BYTES)
                .read_to_end(&mut bytes)
                .ok()
                .map(|_| String::from_utf8_lossy(&bytes).into_owned())
        }
        // Deleted is empty.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    };
    if let Some(text) = text {
        looks.push(Look {
            kind: AlertKind::HostsChanged,
            scope: String::new(),
            values: hosts_values(&text),
        });
    }
    looks
}

#[cfg(not(windows))]
pub fn read() -> Vec<Look> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_split_however_they_were_written() {
        let found: Vec<String> = servers("1.1.1.1,8.8.8.8  FE80::1").collect();
        assert_eq!(found, ["1.1.1.1", "8.8.8.8", "fe80::1"]);
        assert_eq!(servers("").count(), 0);
    }

    #[test]
    fn a_proxy_counts_only_while_it_is_on() {
        assert!(proxy_values(false, "a:1", "").is_empty());
        assert!(proxy_values(true, " ", "").is_empty());
        assert_eq!(
            proxy_values(true, "a:1", "http://b/p.pac"),
            ["proxy server a:1", "setup script http://b/p.pac"]
        );
        assert_eq!(proxy_values(false, "a:1", "x"), ["setup script x"]);
    }

    #[test]
    fn hosts_entries_ignore_comments_and_spacing() {
        let text = "\u{feff}# note\r\n\r\n 127.0.0.1\tA.example  # why\r\nbroken\r\n";
        assert_eq!(hosts_values(text), ["127.0.0.1 a.example"]);
    }

    #[test]
    fn a_huge_hosts_file_is_one_value_that_changes_with_it() {
        let line = |i| format!("0.0.0.0 ad{i}.example\n");
        let mut text: String = (0..=HOSTS_LINES).map(line).collect();
        let first = hosts_values(&text);
        assert_eq!(first.len(), 1);
        assert_eq!(first, hosts_values(&text));
        text.push_str("6.6.6.6 bank.example\n");
        assert_ne!(first, hosts_values(&text));
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_can_be_read() {
        let looks = read();
        assert!(looks.iter().any(|l| l.kind == AlertKind::DnsChanged));
    }
}
