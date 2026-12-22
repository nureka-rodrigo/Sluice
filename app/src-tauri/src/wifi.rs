//! Look-alike Wi-Fi: a network by the name of one known as secured, joined
//! with no security. Only while the user has the watch on. Reading the Wi-Fi
//! needs location access for desktop apps, which only the user can give.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::prefs::{load_json, save_json, PrefsState};

const EVERY: Duration = Duration::from_secs(30);
/// Names remembered, those joined longest ago dropped first.
const MOST_KNOWN: usize = 500;

/// A Wi-Fi network this PC is on now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Joined {
    pub ssid: String,
    /// With a password or a certificate both sides must prove.
    pub secured: bool,
}

/// What a look at the Wi-Fi gave.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Not looked yet.
    #[default]
    Unknown,
    Read,
    /// Windows refused: location access for desktop apps is off.
    NeedsLocation,
    /// No Wi-Fi, or it could not be asked.
    NoWifi,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// Names joined with security, the latest last.
    secured: VecDeque<String>,
}

#[derive(Default)]
struct Inner {
    known: Known,
    /// Look-alikes joined now, already told.
    warned: Vec<String>,
    access: Access,
}

impl Inner {
    /// Take in the networks of now. The names to warn of, and whether what is
    /// known changed.
    fn judge(&mut self, joined: &[Joined]) -> (Vec<String>, bool) {
        // Leaving one and joining it again warns again.
        self.warned
            .retain(|w| joined.iter().any(|j| !j.secured && &j.ssid == w));
        let mut warn = Vec::new();
        let mut changed = false;
        for network in joined {
            let known = self.known.secured.iter().position(|s| s == &network.ssid);
            if network.secured {
                if known.is_none_or(|i| i + 1 != self.known.secured.len()) {
                    if let Some(i) = known {
                        self.known.secured.remove(i);
                    }
                    self.known.secured.push_back(network.ssid.clone());
                    if self.known.secured.len() > MOST_KNOWN {
                        self.known.secured.pop_front();
                    }
                    changed = true;
                }
            } else if known.is_some() && !self.warned.contains(&network.ssid) {
                self.warned.push(network.ssid.clone());
                warn.push(network.ssid.clone());
            }
        }
        (warn, changed)
    }

    fn trust(&mut self, ssid: &str) {
        self.known.secured.retain(|s| s != ssid);
        self.warned.retain(|s| s != ssid);
    }
}

/// Managed state.
pub struct WifiState {
    path: PathBuf,
    inner: Mutex<Inner>,
}

impl WifiState {
    pub fn new(path: PathBuf) -> Self {
        let inner = Mutex::new(Inner {
            known: load_json(&path),
            ..Inner::default()
        });
        Self { path, inner }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn save(&self, inner: &Inner) {
        if let Err(e) = save_json(&self.path, &inner.known) {
            eprintln!("could not save the known Wi-Fi names: {e}");
        }
    }
}

/// Look at the Wi-Fi every half minute while the user has the watch on.
pub async fn run(app: AppHandle) {
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let app = app.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || look(&app)).await;
    }
}

fn look(app: &AppHandle) {
    if !app.state::<PrefsState>().get().wifi_watch {
        return;
    }
    let (access, joined) = read();
    let state = app.state::<WifiState>();
    let warn = {
        let mut inner = state.lock();
        inner.access = access;
        if access != Access::Read {
            return;
        }
        let (warn, changed) = inner.judge(&joined);
        if changed {
            state.save(&inner);
        }
        warn
    };
    for ssid in warn {
        let body = format!(
            "{ssid} has been secured before, and this one is not. Check that you joined the right network."
        );
        if let Err(e) = crate::notify::show(app, "Look-alike Wi-Fi?", &body) {
            eprintln!("could not show a notification: {e}");
        }
    }
}

/// The Wi-Fi networks joined now.
#[cfg(windows)]
fn read() -> (Access, Vec<Joined>) {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
    use windows_sys::Win32::NetworkManagement::WiFi::{
        wlan_interface_state_connected, wlan_intf_opcode_current_connection, WlanCloseHandle,
        WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
        WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
    };

    let mut joined = Vec::new();
    let mut access = Access::NoWifi;
    // SAFETY: the handle and every block the calls allocate are freed below,
    // the list's entries follow each other from `InterfaceInfo`, and a block
    // is read as a connection only when it is large enough to be one.
    unsafe {
        let mut version = 0;
        let mut handle: HANDLE = std::ptr::null_mut();
        if WlanOpenHandle(2, std::ptr::null(), &mut version, &mut handle) != 0 {
            return (access, joined);
        }
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(handle, std::ptr::null(), &mut list) == 0 && !list.is_null() {
            let interfaces = std::slice::from_raw_parts(
                (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(),
                (*list).dwNumberOfItems as usize,
            );
            if !interfaces.is_empty() {
                access = Access::Read;
            }
            for interface in interfaces {
                if interface.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut size = 0;
                let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
                let code = WlanQueryInterface(
                    handle,
                    &interface.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    std::ptr::null(),
                    &mut size,
                    &mut data,
                    std::ptr::null_mut(),
                );
                if code == ERROR_ACCESS_DENIED {
                    access = Access::NeedsLocation;
                }
                if code != 0 || data.is_null() {
                    continue;
                }
                if size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                    let now = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
                    let ssid = &now.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                    if len > 0 {
                        let security = &now.wlanSecurityAttributes;
                        joined.push(Joined {
                            ssid: String::from_utf8_lossy(&ssid.ucSSID[..len]).into_owned(),
                            secured: secured(
                                security.bSecurityEnabled != 0,
                                security.dot11AuthAlgorithm,
                            ),
                        });
                    }
                }
                WlanFreeMemory(data);
            }
            WlanFreeMemory(list.cast());
        }
        WlanCloseHandle(handle, std::ptr::null());
    }
    (access, joined)
}

#[cfg(not(windows))]
fn read() -> (Access, Vec<Joined>) {
    (Access::NoWifi, Vec::new())
}

/// Whether both sides had to prove something: not open, not the old shared
/// key, and not encryption with no proof (OWE).
fn secured(enabled: bool, auth: i32) -> bool {
    // DOT11_AUTH_ALGORITHM: 1 open, 2 shared key, 10 OWE, and WPA from 3.
    enabled && auth >= 3 && auth != 10
}

/// What the card shows.
#[derive(Serialize)]
pub struct WifiView {
    on: bool,
    access: Access,
    /// Look-alikes joined now.
    warned: Vec<String>,
}

#[tauri::command]
pub fn wifi_status(
    prefs: tauri::State<'_, PrefsState>,
    state: tauri::State<'_, WifiState>,
) -> WifiView {
    let inner = state.lock();
    WifiView {
        on: prefs.get().wifi_watch,
        access: inner.access,
        warned: inner.warned.clone(),
    }
}

#[tauri::command]
pub async fn wifi_set(app: AppHandle, on: bool) -> Result<(), String> {
    app.state::<PrefsState>().update(|p| p.wifi_watch = on)?;
    {
        let state = app.state::<WifiState>();
        let mut inner = state.lock();
        inner.access = Access::Unknown;
        inner.warned.clear();
    }
    // At once, so that a refusal shows while the user is looking.
    tauri::async_runtime::spawn_blocking(move || look(&app))
        .await
        .map_err(|e| e.to_string())
}

/// The user knows this network has no security now.
#[tauri::command]
pub fn wifi_trust(state: tauri::State<'_, WifiState>, ssid: String) {
    let mut inner = state.lock();
    inner.trust(&ssid);
    state.save(&inner);
}

/// Windows' own page for location access. The address is fixed here.
#[tauri::command]
pub fn open_location_settings() -> Result<(), String> {
    #[cfg(windows)]
    return crate::icons::open_url("ms-settings:privacy-location");
    #[cfg(not(windows))]
    Err("only on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(ssid: &str, secured: bool) -> [Joined; 1] {
        [Joined {
            ssid: ssid.to_owned(),
            secured,
        }]
    }

    #[test]
    fn only_a_known_secured_name_without_security_is_warned_of() {
        let mut inner = Inner::default();
        // An open network never seen secured is just an open network.
        assert_eq!(inner.judge(&on("cafe", false)), (vec![], false));
        assert_eq!(inner.judge(&on("home", true)), (vec![], true));
        assert_eq!(
            inner.judge(&on("home", true)),
            (vec![], false),
            "nothing to save"
        );
        assert_eq!(inner.judge(&on("home", false)).0, ["home"]);
        assert!(inner.judge(&on("home", false)).0.is_empty(), "told once");
        assert!(inner.judge(&[]).0.is_empty());
        assert_eq!(inner.judge(&on("home", false)).0, ["home"], "joined again");
        inner.trust("home");
        assert!(inner.judge(&on("home", false)).0.is_empty());
    }

    #[test]
    fn the_names_kept_are_bounded_and_the_latest_stay() {
        let mut inner = Inner::default();
        inner.judge(&on("first", true));
        for i in 0..MOST_KNOWN {
            inner.judge(&on(&i.to_string(), true));
            inner.judge(&on("first", true));
        }
        assert_eq!(inner.known.secured.len(), MOST_KNOWN);
        assert_eq!(inner.known.secured.back().unwrap(), "first");
    }

    #[test]
    fn what_counts_as_secured() {
        for (enabled, auth, yes) in [
            (false, 1, false),
            (true, 1, false),
            (true, 2, false),
            (true, 4, true),
            (true, 7, true),
            (true, 9, true),
            (true, 10, false),
        ] {
            assert_eq!(secured(enabled, auth), yes, "{enabled} {auth}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn reading_the_wifi_does_not_fail() {
        read();
    }
}
