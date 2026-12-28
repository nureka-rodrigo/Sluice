//! The networks this PC is on, from the files of NetworkManager.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::Path;

const DEVICES: &str = "/run/NetworkManager/devices";
const CONNECTIONS: [&str; 3] = [
    "/etc/NetworkManager/system-connections",
    "/run/NetworkManager/system-connections",
    "/usr/lib/NetworkManager/system-connections",
];
/// Not bridges, tunnels and the like, which are there on any network.
const REAL: [&str; 8] = [
    "wifi",
    "802-11-wireless",
    "ethernet",
    "802-3-ethernet",
    "pppoe",
    "gsm",
    "cdma",
    "bluetooth",
];

/// A network, by the id that stays when it is renamed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub id: String,
    pub name: String,
}

/// Every network a device of this PC is on. None without NetworkManager.
pub fn connected_networks() -> Vec<Network> {
    let mut on = Vec::new();
    for (_, network) in joined() {
        if !on.contains(&network) {
            on.push(network);
        }
    }
    on
}

/// Another machine on a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    pub mac: [u8; 6],
    pub ip: IpAddr,
}

/// The devices this PC has heard from on those of the networks it is on whose
/// id is in `ids`. Nothing is sent to find them. The kernel's table is read as
/// text, which has only the IPv4 addresses.
pub fn devices_on(ids: &HashSet<String>) -> Vec<(String, Vec<Device>)> {
    let mut on = joined();
    on.retain(|(_, network)| ids.contains(&network.id));
    if on.is_empty() {
        return Vec::new();
    }
    let Ok(table) = fs::read_to_string("/proc/net/arp") else {
        return Vec::new();
    };
    // Its own adapters can hear one another on the same network.
    let own: Vec<[u8; 6]> = fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .filter_map(|device| fs::read_to_string(device.ok()?.path().join("address")).ok())
        .filter_map(|address| mac(address.trim()))
        .collect();
    let mut found = BTreeMap::<String, Vec<Device>>::new();
    for (adapter, device) in heard(&table) {
        let network = on.iter().find(|(name, _)| name == adapter);
        if let Some((_, network)) = network.filter(|_| !own.contains(&device.mac)) {
            found.entry(network.id.clone()).or_default().push(device);
        }
    }
    for devices in found.values_mut() {
        devices.sort_unstable();
        devices.dedup_by_key(|d| d.mac);
    }
    found.into_iter().collect()
}

fn mac(text: &str) -> Option<[u8; 6]> {
    let mut bytes = text.split(':').map(|b| u8::from_str_radix(b, 16));
    let mut mac = [0; 6];
    for byte in &mut mac {
        *byte = bytes.next()?.ok()?;
    }
    bytes.next().is_none().then_some(mac)
}

/// The machines that answered in the text of `/proc/net/arp`, each with the
/// adapter it was heard on.
fn heard(table: &str) -> impl Iterator<Item = (&str, Device)> {
    const ANSWERED: u32 = 2;
    const BY_HAND: u32 = 4;
    table.lines().skip(1).filter_map(|line| {
        let field: Vec<&str> = line.split_whitespace().collect();
        let [ip, _, flags, address, _, adapter] = field[..] else {
            return None;
        };
        let flags = u32::from_str_radix(flags.strip_prefix("0x")?, 16).ok()?;
        let device = Device {
            mac: mac(address)?,
            ip: ip.parse().ok()?,
        };
        // Not one that stands for many machines, or for none.
        let one = device.mac[0] & 1 == 0 && device.mac != [0; 6];
        (one && flags & (ANSWERED | BY_HAND) == ANSWERED).then_some((adapter, device))
    })
}

/// The adapters of this PC that are on a network, by name.
fn joined() -> Vec<(String, Network)> {
    let known: Vec<Network> = CONNECTIONS
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(|file| connection(&fs::read_to_string(file.ok()?.path()).ok()?))
        .collect();
    let mut on = Vec::new();
    for device in fs::read_dir("/sys/class/net").into_iter().flatten() {
        let Ok(device) = device else { continue };
        let found = id_on(&device.path()).and_then(|id| known.iter().find(|n| n.id == id));
        if let Some(network) = found {
            let name = device.file_name().to_string_lossy().into_owned();
            on.push((name, network.clone()));
        }
    }
    on
}

fn id_on(device: &Path) -> Option<String> {
    let read = |name: &str| fs::read_to_string(device.join(name)).ok();
    if read("operstate")?.trim() != "up" {
        return None;
    }
    let state = fs::read_to_string(Path::new(DEVICES).join(read("ifindex")?.trim())).ok()?;
    value(&state, "device", "connection-uuid")
}

fn connection(text: &str) -> Option<Network> {
    let of = |key| value(text, "connection", key);
    if !REAL.contains(&of("type")?.as_str()) {
        return None;
    }
    let mut name = of("id")?;
    if name.starts_with("netplan-") {
        // Ubuntu's installer made it. The Wi-Fi's own name says more. One with
        // other than letters in it is a list of numbers.
        let ssid = ["wifi", "802-11-wireless"]
            .iter()
            .find_map(|section| value(text, section, "ssid"));
        name = ssid.filter(|s| !s.contains(';')).unwrap_or(name);
    }
    Some(Network {
        id: of("uuid")?,
        name,
    })
}

/// The value of `key` in `[section]`.
fn value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == section;
        } else if let Some((name, value)) = line.split_once('=').filter(|_| inside) {
            if name.trim() == key {
                return Some(value.trim().replace("\\s", " ").replace("\\\\", "\\"));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_has_an_id_and_a_name() {
        let home = "[connection]\nid=Home 5G\nuuid=5b1f\ntype=wifi\n\n[wifi]\nssid=Home\n";
        let network = |name: &str| {
            Some(Network {
                id: "5b1f".into(),
                name: name.into(),
            })
        };
        assert_eq!(connection(home), network("Home 5G"));
        let netplan = home.replace("Home 5G", "netplan-wlp3s0-Home");
        assert_eq!(connection(&netplan), network("Home"));
        let numbers = netplan.replace("ssid=Home", "ssid=72;195;182;");
        assert_eq!(connection(&numbers), network("netplan-wlp3s0-Home"));
        assert_eq!(connection(&home.replace("wifi", "bridge")), None);
        assert_eq!(connection("[wifi]\nid=x\nuuid=y\ntype=wifi\n"), None);
    }

    #[test]
    fn a_device_says_which_connection_it_uses() {
        let state = "[device]\nmanaged=1\nconnection-uuid=5b1f\nnm-owned=0\n";
        let id = |text| value(text, "device", "connection-uuid");
        assert_eq!(id(state).as_deref(), Some("5b1f"));
        assert_eq!(id("[device]\nmanaged=1\n"), None);
    }

    #[test]
    fn only_a_machine_that_answered_is_a_device() {
        let table =
            "IP address       HW type     Flags       HW address            Mask     Device\n\
            192.168.1.1      0x1         0x2         a4:83:e7:01:02:03     *        wlp3s0\n\
            192.168.1.2      0x1         0x0         00:00:00:00:00:00     *        wlp3s0\n\
            192.168.1.3      0x1         0x6         a4:83:e7:01:02:04     *        wlp3s0\n\
            192.168.1.4      0x1         0x2         01:00:5e:00:00:01     *        wlp3s0\n\
            192.168.1.5      0x1         0x2         a4:83:e7:01:02        *        wlp3s0\n\
            10.0.0.7         0x1         0x2         02:42:00:00:00:07     *        docker0\n";
        let found: Vec<_> = heard(table)
            .map(|(adapter, device)| (adapter, device.ip.to_string(), device.mac[5]))
            .collect();
        assert_eq!(
            found,
            [
                ("wlp3s0", "192.168.1.1".to_owned(), 3),
                ("docker0", "10.0.0.7".to_owned(), 7)
            ]
        );
    }
}
