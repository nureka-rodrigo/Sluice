//! The networks this PC is on, from the files of NetworkManager.

use std::fs;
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
        if let Some(network) = found.filter(|n| !on.contains(*n)) {
            on.push(network.clone());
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
}
