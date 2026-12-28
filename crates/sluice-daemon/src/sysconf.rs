//! Settings that steer traffic and that malware likes to change: the DNS
//! servers set by hand, each user's proxy, and the hosts file. All of them are
//! read from this PC, nothing is asked of the network.

#[cfg(any(target_os = "linux", test))]
mod linux;

use std::collections::HashSet;
use std::net::IpAddr;

use sluice_store::{AlertKind, SettingValue};

/// Longest hosts file read, in bytes.
const HOSTS_BYTES: u64 = 32 << 20;
/// With more lines than this, the lines that only shut a name out are taken
/// as one value: an ad blocker's list would otherwise be kept line by line.
const HOSTS_LINES: usize = 5_000;
/// The most other lines of such a file still kept one by one.
const OTHER_LINES: usize = 200;
/// Longest value compared as it is, and shown, in characters.
const KEY_CHARS: usize = 512;
const SHOWN_CHARS: usize = 200;

/// What one setting holds now.
#[derive(Debug, PartialEq, Eq)]
pub struct Look {
    pub kind: AlertKind,
    /// Whose it is: a user's id for the proxy, else empty.
    pub scope: String,
    pub values: Vec<SettingValue>,
}

/// FNV-1a: the same text gives the same number in every build.
fn hash<'a>(parts: impl IntoIterator<Item = &'a str>) -> u64 {
    parts
        .into_iter()
        .flat_map(|p| p.bytes().chain(*b"\n"))
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
}

/// `text` without the marks that could hide part of it or break a
/// notification.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '?',
            c if c.is_control() => '?',
            c => c,
        })
        .collect()
}

/// One value: what it is told apart by, and what of it is shown.
fn value(key: &str, shown: &str) -> SettingValue {
    let key = match key.char_indices().nth(KEY_CHARS) {
        Some((end, _)) => format!("{}#{:016x}", &key[..end], hash([key])),
        None => key.to_owned(),
    };
    let mut shown = clean(shown);
    if let Some((end, _)) = shown.char_indices().nth(SHOWN_CHARS) {
        shown.truncate(end);
        shown.push('…');
    }
    SettingValue { key, shown }
}

/// The servers of a `NameServer` value, which separates them with spaces or
/// commas.
fn servers(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split([' ', ',', ';'])
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase)
}

/// A proxy address as compared: without a sign-in or a query, which some tools
/// change at every start, and for a proxy on this PC without its port, which
/// they pick at random.
fn proxy_key(address: &str) -> String {
    let address = address.trim();
    let address = address.split(['?', '#']).next().unwrap_or_default();
    let (scheme, rest) = address
        .split_once("://")
        .map_or(("", address), |(s, r)| (s, r));
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    let host_port = host_port.to_ascii_lowercase();
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    let local = host == "localhost" || host.parse::<IpAddr>().is_ok_and(|a| a.is_loopback());
    let kept = if local { host } else { &host_port };
    format!("{}://{kept}{path}", scheme.to_ascii_lowercase())
}

/// What a user's proxy settings send traffic through. Nothing is shown of
/// them: every user of the PC reads the alerts.
fn proxy_values(enabled: bool, server: &str, script: &str) -> Vec<SettingValue> {
    let mut values = Vec::new();
    if enabled {
        // One address, or one for each protocol: `http=a:1;https=b:2`.
        for part in server.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (protocol, address) = part.split_once('=').unwrap_or(("", part));
            let key = format!("server {protocol}={}", proxy_key(address));
            values.push(value(&key, ""));
        }
    }
    if !script.trim().is_empty() {
        values.push(value(&format!("script {}", proxy_key(script)), ""));
    }
    values
}

/// True for the lines Docker Desktop writes anew on every network: its own
/// names, pointed at this PC or the local network.
fn dockers(words: &[&str]) -> bool {
    let near = words[0]
        .parse::<IpAddr>()
        .is_ok_and(|address| match address {
            IpAddr::V4(a) => a.is_private() || a.is_loopback(),
            IpAddr::V6(a) => a.is_loopback(),
        });
    near && words[1..]
        .iter()
        .all(|name| name.to_ascii_lowercase().ends_with(".docker.internal"))
}

/// The entries of a hosts file, without comments and odd spacing. `cut` is the
/// size of a file too long to read whole.
fn hosts_values(text: &str, cut: Option<u64>) -> Vec<SettingValue> {
    let lines: Vec<String> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let entry = line.split('#').next().unwrap_or_default();
            let words: Vec<&str> = entry.split_whitespace().collect();
            (words.len() > 1 && !dockers(&words)).then(|| words.join(" ").to_lowercase())
        })
        .collect();
    let each = |line: &String| value(line, line);
    let mut values: Vec<SettingValue> = if lines.len() <= HOSTS_LINES {
        lines.iter().map(each).collect()
    } else {
        // Lines that send a name nowhere are how blockers work. The others are
        // the ones that can send it somewhere.
        let (shut, other): (Vec<&String>, Vec<&String>) = lines.iter().partition(|l| {
            let address = l.split(' ').next().unwrap_or_default();
            matches!(address, "0.0.0.0" | "127.0.0.1" | "::" | "::1")
        });
        let (mut values, rest) = if other.len() <= OTHER_LINES {
            (other.into_iter().map(each).collect(), shut)
        } else {
            (Vec::new(), lines.iter().collect())
        };
        let version = hash(rest.iter().map(|l| l.as_str()));
        values.push(value(&format!("large {version:016x}"), ""));
        values
    };
    if let Some(size) = cut {
        values.push(value(&format!("size {size}"), ""));
    }
    values
}

#[cfg(windows)]
mod registry {
    use windows_sys::Win32::Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE,
    };
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY, RRF_NOEXPAND, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };

    /// The longest value read, in UTF-16 units. A user sets their own values,
    /// and the service must not hold whatever size they chose.
    const UNITS: usize = 4_096;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// A string value up to its first NUL, as Windows uses it. Empty when
    /// there is none, `None` when it could not be read.
    pub fn text(hive: HKEY, path: &str, name: &str) -> Option<String> {
        let (path, name) = (wide(path), wide(name));
        let mut units = [0u16; UNITS];
        let mut bytes = (UNITS * 2) as u32;
        // SAFETY: both names end in a NUL, and `bytes` is the size of `units`.
        let code = unsafe {
            RegGetValueW(
                hive,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND,
                std::ptr::null_mut(),
                units.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match code {
            ERROR_SUCCESS => {
                let end = units.iter().position(|&u| u == 0).unwrap_or(UNITS);
                Some(String::from_utf16_lossy(&units[..end]))
            }
            ERROR_MORE_DATA => Some("too long to read".to_owned()),
            ERROR_FILE_NOT_FOUND | ERROR_UNSUPPORTED_TYPE => Some(String::new()),
            _ => None,
        }
    }

    /// Whether a number value is set and not 0.
    pub fn flag(hive: HKEY, path: &str, name: &str) -> Option<bool> {
        let (path, name) = (wide(path), wide(name));
        let mut data = 0u32;
        let mut bytes = 4u32;
        // SAFETY: both names end in a NUL, and `data` holds the four bytes.
        let code = unsafe {
            RegGetValueW(
                hive,
                path.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                std::ptr::from_mut(&mut data).cast(),
                &mut bytes,
            )
        };
        match code {
            ERROR_SUCCESS => Some(data != 0),
            ERROR_FILE_NOT_FOUND | ERROR_UNSUPPORTED_TYPE => Some(false),
            _ => None,
        }
    }
}

/// The DNS servers set by hand: for the PC, each adapter, and each network an
/// adapter keeps settings of its own for.
#[cfg(windows)]
fn dns() -> Option<Look> {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE as HIVE;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    use winreg::RegKey;

    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let mut found = Vec::new();
    let mut read_any = false;
    for stack in ["Tcpip", "Tcpip6"] {
        let parameters = format!(r"SYSTEM\CurrentControlSet\Services\{stack}\Parameters");
        let interfaces = format!(r"{parameters}\Interfaces");
        let Ok(key) = machine.open_subkey(&interfaces) else {
            continue;
        };
        read_any = true;
        let mut paths = vec![parameters];
        for adapter in key.enum_keys().flatten() {
            let path = format!(r"{interfaces}\{adapter}");
            if let Ok(key) = key.open_subkey(&adapter) {
                paths.extend(key.enum_keys().flatten().map(|n| format!(r"{path}\{n}")));
            }
            paths.push(path);
        }
        for path in paths {
            for name in ["NameServer", "ProfileNameServer"] {
                found.extend(
                    registry::text(HIVE, &path, name)
                        .iter()
                        .flat_map(|v| servers(v)),
                );
            }
        }
    }
    found.sort();
    found.dedup();
    read_any.then(|| Look {
        kind: AlertKind::DnsChanged,
        scope: String::new(),
        values: found.iter().map(|s| value(s, s)).collect(),
    })
}

/// Each signed-in user's proxy. The service runs as the system, so it is read
/// from their part of the registry.
#[cfg(windows)]
fn proxies() -> Vec<Look> {
    use windows_sys::Win32::System::Registry::HKEY_USERS as HIVE;
    use winreg::enums::HKEY_USERS;
    use winreg::RegKey;

    let users = RegKey::predef(HKEY_USERS);
    let mut looks = Vec::new();
    for sid in users.enum_keys().flatten() {
        // Local and domain accounts, and Entra ID ones.
        let person = sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-");
        if !person || sid.ends_with("_Classes") {
            continue;
        }
        let path = format!(r"{sid}\Software\Microsoft\Windows\CurrentVersion\Internet Settings");
        if users.open_subkey(&path).is_err() {
            continue;
        }
        let (Some(enabled), Some(server), Some(script)) = (
            registry::flag(HIVE, &path, "ProxyEnable"),
            registry::text(HIVE, &path, "ProxyServer"),
            registry::text(HIVE, &path, "AutoConfigURL"),
        ) else {
            continue;
        };
        looks.push(Look {
            kind: AlertKind::ProxyChanged,
            values: proxy_values(enabled, &server, &script),
            scope: sid,
        });
    }
    looks
}

fn hosts_path() -> std::path::PathBuf {
    if cfg!(windows) {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        std::path::PathBuf::from(windows).join(r"System32\drivers\etc\hosts")
    } else {
        "/etc/hosts".into()
    }
}

fn hosts() -> Option<Look> {
    use std::io::Read;

    let path = hosts_path();
    let (bytes, cut) = match std::fs::File::open(path) {
        Ok(file) => {
            let size = file.metadata().ok()?.len();
            let mut bytes = Vec::new();
            file.take(HOSTS_BYTES).read_to_end(&mut bytes).ok()?;
            (bytes, (size > HOSTS_BYTES).then_some(size))
        }
        // Deleted is empty.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Vec::new(), None),
        Err(_) => return None,
    };
    Some(Look {
        kind: AlertKind::HostsChanged,
        scope: String::new(),
        values: hosts_values(&String::from_utf8_lossy(&bytes), cut),
    })
}

/// Read them all. One that cannot be read is left out, so that it is not taken
/// as empty.
pub fn read() -> Vec<Look> {
    #[cfg(target_os = "linux")]
    use linux::{dns, proxies};
    dns().into_iter().chain(proxies()).chain(hosts()).collect()
}

/// The devices on each private network, told apart by their MAC. Windows knows
/// which are private. On Linux they are those in `own`, by id.
pub fn devices(own: &HashSet<String>) -> Vec<(String, Vec<SettingValue>)> {
    #[cfg(windows)]
    let found = {
        let _ = own;
        sluice_limit_win::private_devices()
    };
    #[cfg(target_os = "linux")]
    let found = sluice_limit_linux::networks::devices_on(own);
    found
        .into_iter()
        .map(|(network, devices)| {
            let values = devices.iter().map(|d| device_value(d.mac, d.ip)).collect();
            (network, values)
        })
        .collect()
}

fn device_value(mac: [u8; 6], ip: std::net::IpAddr) -> SettingValue {
    let mac = mac.map(|b| format!("{b:02x}")).join(":");
    SettingValue {
        shown: format!("{mac} at {ip}"),
        key: mac,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(values: &[SettingValue]) -> Vec<&str> {
        values.iter().map(|v| v.key.as_str()).collect()
    }

    #[test]
    fn a_device_is_known_by_its_mac_whatever_its_address() {
        let value = device_value([0xa4, 0x83, 0xe7, 0, 0x2b, 0xff], [192, 168, 1, 9].into());
        assert_eq!(value.key, "a4:83:e7:00:2b:ff");
        assert_eq!(value.shown, "a4:83:e7:00:2b:ff at 192.168.1.9");
    }

    #[test]
    fn servers_are_split_however_they_were_written() {
        let found: Vec<String> = servers("1.1.1.1,8.8.8.8  FE80::1").collect();
        assert_eq!(found, ["1.1.1.1", "8.8.8.8", "fe80::1"]);
        assert_eq!(servers("").count(), 0);
    }

    #[test]
    fn a_proxy_counts_only_while_it_is_on_and_is_never_shown() {
        assert!(proxy_values(false, "a:1", "").is_empty());
        assert!(proxy_values(true, " ", "").is_empty());
        let found = proxy_values(true, "http=A:1;https=b:2", "http://me:pw@C/p.pac?t=9");
        assert_eq!(
            keys(&found),
            [
                "server http=://a:1",
                "server https=://b:2",
                "script http://c/p.pac"
            ]
        );
        assert!(found.iter().all(|v| v.shown.is_empty()));
    }

    #[test]
    fn a_tool_on_this_pc_is_the_same_proxy_at_every_start() {
        assert_eq!(proxy_key("127.0.0.1:1080"), proxy_key("127.0.0.1:50211"));
        assert_eq!(proxy_key("[::1]:9"), "://::1");
        assert_eq!(
            proxy_key("http://localhost:1/pac?secret=1"),
            proxy_key("http://localhost:2/pac?secret=2")
        );
        assert_ne!(proxy_key("10.0.0.1:1"), proxy_key("10.0.0.1:2"));
    }

    #[test]
    fn hosts_entries_ignore_comments_spacing_and_dockers_own() {
        let text = "\u{feff}# note\r\n\r\n 127.0.0.1\tA.example  # why\r\nbroken\r\n\
                    192.168.1.7 host.docker.internal\r\n6.6.6.6 x.docker.internal\r\n";
        assert_eq!(
            keys(&hosts_values(text, None)),
            ["127.0.0.1 a.example", "6.6.6.6 x.docker.internal"]
        );
    }

    #[test]
    fn a_blockers_list_is_one_value_and_other_lines_are_still_named() {
        let mut text: String = (0..=HOSTS_LINES)
            .map(|i| format!("0.0.0.0 ad{i}.example\n"))
            .collect();
        let first = hosts_values(&text, None);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].shown, "");
        assert_eq!(first, hosts_values(&text, None));
        text.push_str("6.6.6.6 bank.example\n");
        let second = hosts_values(&text, None);
        assert_eq!(second[0].shown, "6.6.6.6 bank.example");
        assert_eq!(second[1], first[0]);
        text.push_str("0.0.0.0 antivirus.example\n");
        assert_ne!(hosts_values(&text, None)[1], first[0]);
        assert_eq!(hosts_values(&text, Some(99)).last().unwrap().key, "size 99");
    }

    #[test]
    fn long_and_odd_values_stay_apart_and_safe_to_show() {
        let long = "a".repeat(KEY_CHARS + 10);
        let other = format!("{long}b");
        assert_ne!(value(&long, &long).key, value(&other, &other).key);
        assert_eq!(value(&long, &long).shown.chars().count(), SHOWN_CHARS + 1);
        assert_eq!(value("k", "a\u{1}b\u{202e}c").shown, "a?b?c");
    }

    #[test]
    fn this_pc_can_be_read() {
        let looks = read();
        for kind in [AlertKind::DnsChanged, AlertKind::HostsChanged] {
            assert!(looks.iter().any(|l| l.kind == kind), "{kind:?}");
        }
    }
}
