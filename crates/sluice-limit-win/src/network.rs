//! Which networks this PC is on, from the Network List Manager.

use windows::Win32::Networking::NetworkListManager::{
    INetwork, INetworkListManager, NetworkListManager, NLM_ENUM_NETWORK_CONNECTED,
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

#[cfg(test)]
mod tests {
    #[test]
    fn reading_the_networks_does_not_fail() {
        super::read().unwrap();
    }
}
