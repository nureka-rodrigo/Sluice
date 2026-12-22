//! Which networks this PC is on, from the Network List Manager, and which
//! other devices are on them, from the neighbor table.

use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr::NonNull;

use windows::core::GUID;
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceLuidToGuid, FreeMibTable, GetIfTable2, GetIpNetTable2, MIB_IF_ROW2,
    MIB_IF_TABLE2, MIB_IPNET_ROW2, MIB_IPNET_TABLE2,
};
use windows::Win32::Networking::NetworkListManager::{
    INetwork, INetworkConnection, INetworkListManager, NetworkListManager,
    NLM_ENUM_NETWORK_CONNECTED, NLM_NETWORK_CATEGORY_PRIVATE,
};
use windows::Win32::Networking::WinSock::{
    NlnsPermanent, NlnsProbe, AF_INET, AF_INET6, AF_UNSPEC, NL_NEIGHBOR_STATE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

use crate::com::Com;

/// The most networks looked at.
const MOST: usize = 16;

/// A network Windows has joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    /// Windows gives the same network the same one each time.
    pub id: String,
    /// The name Windows shows, such as a Wi-Fi network's.
    pub name: String,
}

/// The connected networks, those with internet first, then by name. Empty when
/// there is none or they could not be read.
pub fn connected_networks() -> Vec<Network> {
    read().unwrap_or_default()
}

fn read() -> windows::core::Result<Vec<Network>> {
    let _com = Com::new();
    let mut found = Vec::new();
    // SAFETY: COM is set up above and outlives every pointer made here.
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let networks = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED)?;
        while found.len() < MOST {
            let mut next: [Option<INetwork>; 1] = [None];
            let mut count = 0;
            networks.Next(&mut next, Some(&mut count))?;
            let Some(network) = next[0].take().filter(|_| count == 1) else {
                break;
            };
            let internet = network
                .IsConnectedToInternet()
                .is_ok_and(|yes| yes.as_bool());
            // One that goes away while it is read is left out, not the rest.
            let (Ok(name), Ok(id)) = (network.GetName(), network.GetNetworkId()) else {
                continue;
            };
            found.push((
                !internet,
                Network {
                    name: name.to_string(),
                    id: format!("{:032x}", id.to_u128()),
                },
            ));
        }
    }
    found.sort_by(|a, b| (a.0, &a.1.name, &a.1.id).cmp(&(b.0, &b.1.name, &b.1.id)));
    Ok(found.into_iter().map(|(_, n)| n).collect())
}

/// Another machine on a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Device {
    pub mac: [u8; 6],
    pub ip: IpAddr,
}

/// The devices Windows has heard from on each connected network marked as
/// private, by network id. Nothing is sent to find them. A network that could
/// not be read is left out.
pub fn private_devices() -> Vec<(String, Vec<Device>)> {
    let adapters = private_adapters().unwrap_or_default();
    if adapters.is_empty() {
        return Vec::new();
    }
    let Some(mut neighbors) = neighbors() else {
        return Vec::new();
    };
    // Its own adapters can hear one another on the same network.
    let own = own_addresses();
    neighbors.retain(|(_, device)| !own.contains(&device.mac));
    let mut found: Vec<(String, Vec<Device>)> = Vec::new();
    for (network, adapter) in adapters {
        let here = neighbors.iter().filter(|n| n.0 == adapter).map(|n| n.1);
        match found.iter_mut().find(|(id, _)| *id == network) {
            Some((_, devices)) => devices.extend(here),
            None => found.push((network, here.collect())),
        }
    }
    for (_, devices) in &mut found {
        one_per_machine(devices);
    }
    found
}

/// Each MAC once, with its IPv4 address where it has one.
fn one_per_machine(devices: &mut Vec<Device>) {
    // IPv4 addresses order before IPv6 ones.
    devices.sort_unstable();
    devices.dedup_by_key(|d| d.mac);
}

/// The connected private networks and the adapters they are on.
fn private_adapters() -> windows::core::Result<Vec<(String, GUID)>> {
    let _com = Com::new();
    let mut found = Vec::new();
    // SAFETY: COM is set up above and outlives every pointer made here.
    unsafe {
        let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        let networks = manager.GetNetworks(NLM_ENUM_NETWORK_CONNECTED)?;
        for _ in 0..MOST {
            let mut next: [Option<INetwork>; 1] = [None];
            let mut count = 0;
            networks.Next(&mut next, Some(&mut count))?;
            let Some(network) = next[0].take().filter(|_| count == 1) else {
                break;
            };
            // A public or work network is full of strangers, which is no news.
            if network.GetCategory().ok() != Some(NLM_NETWORK_CATEGORY_PRIVATE) {
                continue;
            }
            let (Ok(id), Ok(connections)) =
                (network.GetNetworkId(), network.GetNetworkConnections())
            else {
                continue;
            };
            for _ in 0..MOST {
                let mut next: [Option<INetworkConnection>; 1] = [None];
                let mut count = 0;
                if connections.Next(&mut next, Some(&mut count)).is_err() {
                    break;
                }
                let Some(connection) = next[0].take().filter(|_| count == 1) else {
                    break;
                };
                if let Ok(adapter) = connection.GetAdapterId() {
                    found.push((format!("{:032x}", id.to_u128()), adapter));
                }
            }
        }
    }
    Ok(found)
}

/// The MAC addresses of this PC's own adapters.
fn own_addresses() -> Vec<[u8; 6]> {
    let mut table = MaybeUninit::<*mut MIB_IF_TABLE2>::uninit();
    // SAFETY: the call allocates the table, which is freed below, and has set
    // the pointer when it succeeds. Its rows follow each other from `Table`,
    // `NumEntries` of them.
    unsafe {
        if GetIfTable2(table.as_mut_ptr()).is_err() {
            return Vec::new();
        }
        let Some(table) = NonNull::new(table.assume_init()) else {
            return Vec::new();
        };
        let table = table.as_ptr();
        let rows = std::slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let own = rows
            .iter()
            .filter(|row| row.PhysicalAddressLength == 6)
            .filter_map(|row| row.PhysicalAddress[..6].try_into().ok())
            .collect();
        FreeMibTable(table.cast());
        own
    }
}

/// The neighbor table: each device with the adapter it was heard on.
fn neighbors() -> Option<Vec<(GUID, Device)>> {
    let mut table = MaybeUninit::<*mut MIB_IPNET_TABLE2>::uninit();
    // SAFETY: the call allocates the table, which is freed below, and has set
    // the pointer when it succeeds. Its rows follow each other from `Table`,
    // `NumEntries` of them.
    unsafe {
        if GetIpNetTable2(AF_UNSPEC, table.as_mut_ptr()).is_err() {
            return None;
        }
        let table = NonNull::new(table.assume_init())?.as_ptr();
        let rows = std::slice::from_raw_parts(
            (&raw const (*table).Table).cast::<MIB_IPNET_ROW2>(),
            (*table).NumEntries as usize,
        );
        let mut found = Vec::new();
        for row in rows {
            let Some(mac) = machine(&row.PhysicalAddress, row.PhysicalAddressLength, row.State)
            else {
                continue;
            };
            let ip = match row.Address.si_family {
                family if family == AF_INET => IpAddr::V4(Ipv4Addr::from(
                    row.Address.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes(),
                )),
                family if family == AF_INET6 => {
                    IpAddr::V6(Ipv6Addr::from(row.Address.Ipv6.sin6_addr.u.Byte))
                }
                _ => continue,
            };
            let mut adapter = GUID::zeroed();
            if ConvertInterfaceLuidToGuid(&row.InterfaceLuid, &mut adapter).is_ok() {
                found.push((adapter, Device { mac, ip }));
            }
        }
        FreeMibTable(table.cast());
        Some(found)
    }
}

/// The MAC of a row that stands for one machine that has answered: not a
/// broadcast or multicast entry, and not an address still being asked about.
fn machine(address: &[u8], length: u32, state: NL_NEIGHBOR_STATE) -> Option<[u8; 6]> {
    let mac: [u8; 6] = address.get(..6)?.try_into().ok()?;
    // From probe up to, and not including, the fixed entries Windows makes.
    let heard = (NlnsProbe.0..NlnsPermanent.0).contains(&state.0);
    (length == 6 && heard && mac[0] & 1 == 0 && mac != [0; 6]).then_some(mac)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Networking::WinSock::{NlnsIncomplete, NlnsReachable, NlnsStale};

    use super::*;

    #[test]
    fn reading_the_networks_does_not_fail() {
        super::read().unwrap();
    }

    #[test]
    fn reading_the_devices_does_not_fail() {
        private_adapters().unwrap();
        assert!(neighbors().is_some());
        assert!(!own_addresses().is_empty());
    }

    #[test]
    fn only_a_machine_that_answered_is_a_device() {
        let mac = [0xa4, 0x83, 0xe7, 1, 2, 3];
        assert_eq!(machine(&mac, 6, NlnsReachable), Some(mac));
        assert_eq!(machine(&mac, 6, NlnsStale), Some(mac));
        assert_eq!(machine(&mac, 6, NlnsIncomplete), None);
        assert_eq!(machine(&mac, 6, NlnsPermanent), None);
        assert_eq!(machine(&mac, 0, NlnsReachable), None);
        assert_eq!(machine(&[0xff; 6], 6, NlnsStale), None);
        assert_eq!(machine(&[0x01, 0, 0x5e, 0, 0, 1], 6, NlnsStale), None);
        assert_eq!(machine(&[0; 6], 6, NlnsStale), None);
    }

    #[test]
    fn a_machine_counts_once_by_its_ipv4_address() {
        let device = |last: u8, ip: &str| Device {
            mac: [2, 0, 0, 0, 0, last],
            ip: ip.parse().unwrap(),
        };
        let mut found = vec![
            device(1, "fe80::1"),
            device(2, "192.168.1.3"),
            device(1, "192.168.1.2"),
        ];
        one_per_machine(&mut found);
        assert_eq!(found, [device(1, "192.168.1.2"), device(2, "192.168.1.3")]);
    }
}
