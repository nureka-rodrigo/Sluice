//! Where Linux keeps the watched settings. What only reads text or bytes
//! builds on every system, for its tests.

use std::collections::{BTreeMap, HashSet};

use sluice_store::SettingValue;

use super::{proxy_values, servers};

/// The lines `key=value` of a settings file, each with the section it is in.
fn settings(text: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut section = "";
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
            return None;
        }
        if line.starts_with(['#', ';']) {
            return None;
        }
        let (key, value) = line.split_once('=')?;
        Some((section, key.trim(), value.trim()))
    })
}

/// The DNS servers in a file of NetworkManager or systemd.
fn dns_in(text: &str) -> Vec<String> {
    settings(text)
        .filter(|(section, key, _)| match *section {
            // A connection of NetworkManager.
            "ipv4" | "ipv6" => *key == "dns",
            // systemd's resolver, and its networks.
            "Resolve" => matches!(*key, "DNS" | "FallbackDNS"),
            "Network" => *key == "DNS",
            // What NetworkManager uses instead of every network's own.
            section => section.starts_with("global-dns-domain-") && *key == "servers",
        })
        .flat_map(|(_, _, value)| servers(value))
        .collect()
}

/// The servers of a `resolv.conf`.
fn nameservers(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("nameserver"))
            .then(|| words.next())?
            .map(str::to_ascii_lowercase)
    })
}

/// The servers of `/etc/resolv.conf` that did not come from the network:
/// those that are in none of the `made` files, which NetworkManager and
/// systemd write for themselves.
fn by_hand(resolv: &str, made: &[String]) -> Vec<String> {
    let known: HashSet<String> = made.iter().flat_map(|text| nameservers(text)).collect();
    nameservers(resolv).filter(|s| !known.contains(s)).collect()
}

/// The proxies that `/etc/environment` gives every program.
fn environment_proxies(text: &str) -> Vec<SettingValue> {
    let found: BTreeMap<String, String> = settings(text)
        .filter_map(|(_, name, address)| {
            let name = name.strip_prefix("export ").unwrap_or(name).trim();
            let protocol = name.to_ascii_lowercase().strip_suffix("_proxy")?.to_owned();
            (protocol != "no").then(|| (protocol, address.trim_matches(['"', '\'']).to_owned()))
        })
        .collect();
    proxy_values(true, &joined(&found), "")
}

/// `http=a:1;https=b:2`, as `proxy_values` reads it.
fn joined(proxies: &BTreeMap<String, String>) -> String {
    let each = proxies
        .iter()
        .filter(|(_, address)| !address.is_empty())
        .map(|(protocol, address)| format!("{protocol}={address}"));
    each.collect::<Vec<_>>().join(";")
}

/// The proxies in KDE's `kioslaverc`.
fn kde_proxies(text: &str) -> Vec<SettingValue> {
    let mut found = BTreeMap::new();
    let (mut kind, mut script) = ("", "");
    for (section, key, value) in settings(text) {
        if section != "Proxy Settings" {
            continue;
        }
        // Marks such as `[$e]` can follow the name.
        match key.split('[').next().unwrap_or_default() {
            "ProxyType" => kind = value,
            "Proxy Config Script" => script = value,
            name => {
                if let Some(protocol) = name.strip_suffix("Proxy") {
                    // The port follows a space.
                    found.insert(protocol.to_owned(), value.replace(' ', ":"));
                }
            }
        }
    }
    match kind {
        "1" => proxy_values(true, &joined(&found), ""),
        "2" => proxy_values(false, "", script),
        _ => Vec::new(),
    }
}

/// The proxies in the database of GNOME's settings. `None` when it is not one.
fn gnome_proxies(database: &[u8]) -> Option<Vec<SettingValue>> {
    let stored = dconf(database, "/system/proxy/")?;
    let text = |key: &str| {
        // The text, its end, and then a mark and what kind it is.
        let bytes = stored.get(key)?.strip_suffix(b"\0\0s")?;
        std::str::from_utf8(bytes).ok()
    };
    let number = |key: &str| {
        let bytes = stored.get(key)?.strip_suffix(b"\0i")?;
        Some(i32::from_le_bytes(bytes.try_into().ok()?))
    };
    Some(match text("mode") {
        Some("manual") => {
            let found = ["http", "https", "ftp", "socks"]
                .into_iter()
                .filter_map(|protocol| {
                    let host = text(&format!("{protocol}/host")).filter(|h| !h.is_empty())?;
                    let port = number(&format!("{protocol}/port")).unwrap_or(0);
                    Some((protocol.to_owned(), format!("{host}:{port}")))
                })
                .collect();
            proxy_values(true, &joined(&found), "")
        }
        Some("auto") => proxy_values(false, "", text("autoconfig-url").unwrap_or_default()),
        _ => Vec::new(),
    })
}

/// The stored values below `folder` in a dconf database, by the rest of their
/// name. The file is GLib's GVDB: a header, and a hash table whose items name
/// their parent and hold the last part of their own name.
fn dconf<'a>(data: &'a [u8], folder: &str) -> Option<BTreeMap<String, &'a [u8]>> {
    const ITEM: usize = 24;
    let number = |at: usize| -> Option<usize> {
        let bytes = data.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    if !data.starts_with(b"GVariant") {
        return None;
    }
    let (start, end) = (number(16)?, number(20)?);
    // The upper bits of the first number are for something else.
    let words = (number(start)? & 0x07ff_ffff) + number(start.checked_add(4)?)?;
    let first = start.checked_add(8 + words * 4)?;
    let count = end.min(data.len()).checked_sub(first)? / ITEM;
    let name = |item: usize| -> Option<&'a [u8]> {
        let at = first + item * ITEM;
        let from = number(at + 8)?;
        let length = u16::from_le_bytes(data.get(at + 12..at + 14)?.try_into().ok()?);
        data.get(from..from.checked_add(length.into())?)
    };
    let mut found = BTreeMap::new();
    for item in 0..count {
        let at = first + item * ITEM;
        if data.get(at + 14) != Some(&b'v') {
            continue;
        }
        let mut parts = Vec::new();
        let mut next = item;
        // No name has more parts, and a broken file could go in circles.
        while next < count && parts.len() < 16 {
            parts.push(name(next)?);
            next = number(first + next * ITEM + 4)?;
        }
        parts.reverse();
        let full = parts.concat();
        let key = std::str::from_utf8(&full).ok();
        if let Some(key) = key.and_then(|k| k.strip_prefix(folder)) {
            let value = data.get(number(at + 16)?..number(at + 20)?)?;
            found.insert(key.to_owned(), value);
        }
    }
    Some(found)
}

/// Each person's number and home in the text of `/etc/passwd`.
fn homes(passwd: &str) -> BTreeMap<u32, &str> {
    passwd
        .lines()
        .filter_map(|line| {
            let field: Vec<&str> = line.split(':').collect();
            let (id, home) = (field.get(2)?.parse().ok()?, *field.get(5)?);
            // The numbers below are for the system's own accounts.
            (id >= 1_000 && home.starts_with('/')).then_some((id, home))
        })
        .collect()
}

#[cfg(target_os = "linux")]
pub use here::{dns, proxies};

#[cfg(target_os = "linux")]
mod here {
    use std::fs;
    use std::io::{self, ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};

    use sluice_store::AlertKind;

    use super::super::{value, Look};
    use super::{by_hand, dns_in, environment_proxies, gnome_proxies, homes, kde_proxies};

    /// The longest file read. Users write some of them, and the service must
    /// not hold whatever size they chose.
    const BYTES: u64 = 8 << 20;

    /// A file, empty when there is none.
    fn bytes(path: &Path) -> io::Result<Vec<u8>> {
        // A user could have put a link or a pipe there, to have the service
        // open something else or wait for ever.
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path);
        let file = match file {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            file => file?,
        };
        let about = file.metadata()?;
        if !about.is_file() || about.len() > BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut found = Vec::new();
        file.take(BYTES).read_to_end(&mut found)?;
        Ok(found)
    }

    fn text(path: &Path) -> io::Result<String> {
        bytes(path).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// A file of the system, which may be a link to another. One that is
    /// switched off by a link to `/dev/null` is empty.
    fn system(path: &Path) -> io::Result<String> {
        match fs::canonicalize(path) {
            Ok(real) if real.is_file() => text(&real),
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(String::new()),
        }
    }

    /// The files of a folder, none when it is not there.
    fn files(folder: &str) -> io::Result<Vec<PathBuf>> {
        let all = match fs::read_dir(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            all => all?,
        };
        let all = all.map(|entry| Ok(entry?.path()));
        all.filter(|path| !path.as_ref().is_ok_and(|p| p.is_dir()))
            .collect()
    }

    /// The DNS servers set by hand, for the PC and for each network.
    pub fn dns() -> Option<Look> {
        let mut found = set_by_hand().ok()?;
        found.sort();
        found.dedup();
        Some(Look {
            kind: AlertKind::DnsChanged,
            scope: String::new(),
            values: found.iter().map(|s| value(s, s)).collect(),
        })
    }

    fn set_by_hand() -> io::Result<Vec<String>> {
        let mut paths: Vec<PathBuf> = vec![
            "/etc/NetworkManager/NetworkManager.conf".into(),
            "/etc/systemd/resolved.conf".into(),
        ];
        for folder in [
            "/etc/NetworkManager/system-connections",
            "/run/NetworkManager/system-connections",
            "/etc/NetworkManager/conf.d",
            "/etc/systemd/resolved.conf.d",
            "/etc/systemd/network",
        ] {
            paths.extend(files(folder)?);
        }
        let mut found = Vec::new();
        for path in paths {
            found.extend(dns_in(&system(&path)?));
        }
        // Their own files are read before and after, as the network can change
        // meanwhile. Without them nobody knows who wrote the servers there.
        let mut made = made()?;
        if !made.is_empty() {
            let resolv = system(Path::new("/etc/resolv.conf"))?;
            made.extend(self::made()?);
            found.extend(by_hand(&resolv, &made));
        }
        Ok(found)
    }

    /// What NetworkManager and systemd write of the servers in use.
    fn made() -> io::Result<Vec<String>> {
        let mut found = Vec::new();
        for path in [
            "/run/NetworkManager/resolv.conf",
            "/run/NetworkManager/no-stub-resolv.conf",
            "/run/systemd/resolve/resolv.conf",
            "/run/systemd/resolve/stub-resolv.conf",
        ] {
            let text = text(Path::new(path))?;
            if !text.is_empty() {
                found.push(text);
            }
        }
        Ok(found)
    }

    /// The proxies of the system, and of each user who is signed in.
    pub fn proxies() -> Vec<Look> {
        let look = |scope, values| Look {
            kind: AlertKind::ProxyChanged,
            scope,
            values,
        };
        let mut looks = Vec::new();
        if let Ok(text) = text(Path::new("/etc/environment")) {
            looks.push(look(String::new(), environment_proxies(&text)));
        }
        let accounts = text(Path::new("/etc/passwd")).unwrap_or_default();
        for (id, home) in homes(&accounts) {
            // There for as long as the user is signed in.
            if !Path::new("/run/user").join(id.to_string()).exists() {
                continue;
            }
            let config = Path::new(home).join(".config");
            let gnome = match bytes(&config.join("dconf/user")) {
                Ok(none) if none.is_empty() => Some(Vec::new()),
                database => database.ok().and_then(|d| gnome_proxies(&d)),
            };
            let kde = text(&config.join("kioslaverc")).map(|t| kde_proxies(&t));
            if let (Some(mut values), Ok(kde)) = (gnome, kde) {
                values.extend(kde);
                values.sort_by(|a, b| a.key.cmp(&b.key));
                values.dedup();
                looks.push(look(id.to_string(), values));
            }
        }
        looks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(values: &[SettingValue]) -> Vec<&str> {
        values.iter().map(|v| v.key.as_str()).collect()
    }

    #[test]
    fn dns_is_read_from_every_kind_of_file() {
        let connection = "[connection]\nid=dns\n[ipv4]\ndns=1.1.1.1;8.8.8.8;\ndns-search=a;\n\
                          [ipv6]\n#dns=::2\ndns=2606:4700::1111;\n";
        assert_eq!(
            dns_in(connection),
            ["1.1.1.1", "8.8.8.8", "2606:4700::1111"]
        );
        let resolved =
            "[Resolve]\nDNS=9.9.9.9 1.0.0.1#one.example\nDNS=::9\n#FallbackDNS=8.8.8.8\n";
        assert_eq!(dns_in(resolved), ["9.9.9.9", "1.0.0.1#one.example", "::9"]);
        let global = "[main]\ndns=default\n[global-dns-domain-*]\nservers=6.6.6.6,7.7.7.7\n";
        assert_eq!(dns_in(global), ["6.6.6.6", "7.7.7.7"]);
        assert_eq!(
            dns_in("[Match]\nName=e*\n[Network]\nDNS=5.5.5.5\n"),
            ["5.5.5.5"]
        );
    }

    #[test]
    fn a_server_the_network_gave_is_not_set_by_hand() {
        let made = ["nameserver 192.168.1.1\n".to_owned()];
        let mine = "# mine\nsearch lan\nnameserver 192.168.1.1\nnameserver 6.6.6.6\n";
        assert_eq!(by_hand(mine, &made), ["6.6.6.6"]);
        assert!(by_hand("nameserver\n", &made).is_empty());
    }

    #[test]
    fn proxies_of_the_environment_count_once() {
        let text = "PATH=\"/usr/bin\"\nhttp_proxy=\"http://me:pw@P.example:8080/\"\n\
                    HTTP_PROXY=http://p.example:8080/\nexport ALL_PROXY='socks5://b:1'\n\
                    no_proxy=localhost\nhttps_proxy=\n";
        assert_eq!(
            keys(&environment_proxies(text)),
            [
                "server all=socks5://b:1",
                "server http=http://p.example:8080/"
            ]
        );
    }

    #[test]
    fn kdes_proxies_count_only_while_they_are_on() {
        let with = |kind: u8| {
            kde_proxies(&format!(
                "[Proxy Settings]\nProxyType={kind}\nhttpProxy[$e]=http://a 8080\nsocksProxy=\n\
                 Proxy Config Script=http://c/p.pac\n[Other]\nftpProxy=x 1\n"
            ))
        };
        assert_eq!(keys(&with(1)), ["server http=http://a:8080"]);
        assert_eq!(keys(&with(2)), ["script http://c/p.pac"]);
        assert!(with(0).is_empty() && with(3).is_empty());
    }

    /// A database with these values, as GLib writes it: each folder and each
    /// value is an item that names its parent.
    fn database(values: &[(&str, &[u8])]) -> Vec<u8> {
        const NONE: u32 = u32::MAX;
        let mut items: Vec<(String, u32, Option<&[u8]>)> = vec![("/".into(), NONE, None)];
        for (path, value) in values {
            let mut parent = 0;
            let mut parts = path[1..].split_inclusive('/').peekable();
            while let Some(part) = parts.next() {
                let value = parts.peek().is_none().then_some(*value);
                let same = |i: &(String, u32, Option<&[u8]>)| i.0 == part && i.1 == parent;
                parent = match items.iter().position(same) {
                    Some(at) => at as u32,
                    None => {
                        items.push((part.to_owned(), parent, value));
                        items.len() as u32 - 1
                    }
                };
            }
        }
        // One word of the filter and two of the hash table are skipped.
        let first = 24 + 8 + 3 * 4;
        let end = first + items.len() * 24;
        let mut table = Vec::new();
        let mut rest = Vec::new();
        for (name, parent, value) in &items {
            let key = end + rest.len();
            rest.extend(name.as_bytes());
            let from = end + rest.len();
            rest.extend(value.unwrap_or_default());
            let to = end + rest.len();
            table.extend([0, *parent, key as u32].map(u32::to_le_bytes).concat());
            table.extend((name.len() as u16).to_le_bytes());
            table.extend([if value.is_some() { b'v' } else { b'L' }, 0]);
            table.extend([from as u32, to as u32].map(u32::to_le_bytes).concat());
        }
        let head = [0, 0, 24, end as u32, 1 | 5 << 27, 2, 0, 0, 0];
        let head = head.map(u32::to_le_bytes).concat();
        [&b"GVariant"[..], &head, &table, &rest].concat()
    }

    #[test]
    fn gnomes_proxies_count_only_while_they_are_on() {
        let with = |mode: &[u8]| {
            let data = database(&[
                ("/org/gnome/mode", b"manual\0\0s"),
                ("/system/proxy/mode", mode),
                ("/system/proxy/autoconfig-url", b"http://c/p.pac\0\0s"),
                ("/system/proxy/http/host", b"A.example\0\0s"),
                ("/system/proxy/http/port", b"\x90\x1f\0\0\0i"),
                ("/system/proxy/https/host", b"\0\0s"),
            ]);
            gnome_proxies(&data).unwrap()
        };
        assert_eq!(
            keys(&with(b"manual\0\0s")),
            ["server http=://a.example:8080"]
        );
        assert_eq!(keys(&with(b"auto\0\0s")), ["script http://c/p.pac"]);
        assert!(with(b"none\0\0s").is_empty());
        assert!(gnome_proxies(&database(&[])).unwrap().is_empty());
    }

    #[test]
    fn a_broken_database_is_not_taken_as_empty_and_does_no_harm() {
        let whole = database(&[("/system/proxy/mode", b"manual\0\0s")]);
        assert_eq!(gnome_proxies(b""), None);
        for end in 0..whole.len() {
            let _ = gnome_proxies(&whole[..end]);
        }
        for at in 0..whole.len() {
            let mut broken = whole.clone();
            broken[at] = 0xff;
            let _ = gnome_proxies(&broken);
        }
    }

    #[test]
    fn only_people_have_a_home_to_look_in() {
        let text = "root:x:0:0:root:/root:/bin/bash\nana:x:1000:1000:Ana,,,:/home/ana:/bin/bash\n\
                    broken\nodd:x:1001:1001::nowhere:/bin/sh\n";
        assert_eq!(homes(text), BTreeMap::from([(1000, "/home/ana")]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn this_pc_can_be_read() {
        assert!(dns().is_some());
        assert!(proxies().iter().any(|look| look.scope.is_empty()));
    }
}
