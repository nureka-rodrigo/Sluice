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
    /// The name's own bytes: two names must not become one by how they read.
    pub ssid: Vec<u8>,
    /// With a password or a certificate both sides must prove.
    pub secured: bool,
}

impl Joined {
    fn key(&self) -> String {
        self.ssid.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// What a look at the Wi-Fi gave.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
// Only Windows asks for location access.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Access {
    /// Not looked yet, or it could not be read this time.
    #[default]
    Unknown,
    Read,
    NotConnected,
    /// Windows refused: location access for desktop apps is off.
    NeedsLocation,
    /// No Wi-Fi on this PC, or it is switched off.
    NoWifi,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// Names joined with security, the latest last.
    secured: VecDeque<String>,
    /// Names the user expects to find without security too.
    expected: VecDeque<String>,
}

/// A look-alike joined now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warned {
    key: String,
    name: String,
}

#[derive(Default)]
struct Inner {
    known: Known,
    /// Look-alikes joined now, already told.
    warned: Vec<Warned>,
    access: Access,
}

impl Inner {
    /// Take in what a look gave. The look-alikes to tell of, and whether what
    /// is known changed.
    fn take(&mut self, access: Access, joined: &[Joined]) -> (Vec<Warned>, bool) {
        self.access = access;
        match access {
            Access::Read | Access::NotConnected => self.judge(joined),
            // Nothing says it is still joined, so joining it again warns again.
            Access::NoWifi | Access::NeedsLocation => {
                self.warned.clear();
                (Vec::new(), false)
            }
            Access::Unknown => (Vec::new(), false),
        }
    }

    fn judge(&mut self, joined: &[Joined]) -> (Vec<Warned>, bool) {
        // Leaving one and joining it again warns again.
        self.warned
            .retain(|w| joined.iter().any(|j| !j.secured && j.key() == w.key));
        let mut warn = Vec::new();
        let mut changed = false;
        for network in joined {
            let key = network.key();
            let known = self.known.secured.iter().position(|s| s == &key);
            if network.secured {
                if known.is_none_or(|i| i + 1 != self.known.secured.len()) {
                    if let Some(i) = known {
                        self.known.secured.remove(i);
                    }
                    keep(&mut self.known.secured, key);
                    changed = true;
                }
            } else if known.is_some()
                && !self.known.expected.contains(&key)
                && !self.warned.iter().any(|w| w.key == key)
            {
                let told = Warned {
                    key,
                    name: String::from_utf8_lossy(&network.ssid).into_owned(),
                };
                self.warned.push(told.clone());
                warn.push(told);
            }
        }
        (warn, changed)
    }

    fn trust(&mut self, key: &str) {
        self.warned.retain(|w| w.key != key);
        if !self.known.expected.iter().any(|s| s == key) {
            keep(&mut self.known.expected, key.to_owned());
        }
    }
}

fn keep(names: &mut VecDeque<String>, name: String) {
    names.push_back(name);
    if names.len() > MOST_KNOWN {
        names.pop_front();
    }
}

/// Managed state.
pub struct WifiState {
    path: PathBuf,
    inner: Mutex<Inner>,
    /// One look at a time.
    looking: Mutex<()>,
}

impl WifiState {
    pub fn new(path: PathBuf) -> Self {
        let inner = Mutex::new(Inner {
            known: load_json(&path),
            ..Inner::default()
        });
        Self {
            path,
            inner,
            looking: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn save(&self, inner: &Inner) -> Result<(), String> {
        save_json(&self.path, &inner.known).map_err(|e| e.to_string())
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
    let state = app.state::<WifiState>();
    let _one = state
        .looking
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let on = || app.state::<PrefsState>().get().wifi_watch;
    if !on() {
        return;
    }
    let (access, joined) = read();
    let warn = {
        let mut inner = state.lock();
        // It may have been turned off while the Wi-Fi was read.
        if !on() {
            return;
        }
        let (warn, changed) = inner.take(access, &joined);
        if changed {
            if let Err(e) = state.save(&inner) {
                eprintln!("could not save the known Wi-Fi names: {e}");
            }
        }
        warn
    };
    for network in warn {
        let body = format!(
            "{} has been secured before, and this one is not. Check that you joined the right network.",
            network.name
        );
        if let Err(e) = crate::notify::show(app, "Look-alike Wi-Fi?", &body) {
            eprintln!("could not show a notification: {e}");
        }
    }
}

/// `wlanapi.dll` is not on every Windows (Server leaves it out), so it is
/// looked up when asked for rather than needed for the app to start.
#[cfg(windows)]
mod wlan {
    use core::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::NetworkManagement::WiFi::{
        WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE, WLAN_OPCODE_VALUE_TYPE,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    type Open = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
    type Close = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
    type Enumerate =
        unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32;
    type Query = unsafe extern "system" fn(
        HANDLE,
        *const GUID,
        WLAN_INTF_OPCODE,
        *const c_void,
        *mut u32,
        *mut *mut c_void,
        *mut WLAN_OPCODE_VALUE_TYPE,
    ) -> u32;
    type Free = unsafe extern "system" fn(*const c_void);

    #[derive(Clone, Copy)]
    pub struct Api {
        pub open: Open,
        pub close: Close,
        pub enumerate: Enumerate,
        pub query: Query,
        pub free: Free,
    }

    pub fn api() -> Option<Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        *API.get_or_init(load)
    }

    fn load() -> Option<Api> {
        let name: Vec<u16> = "wlanapi.dll\0".encode_utf16().collect();
        // SAFETY: the name is NUL-terminated, only System32 is searched, the
        // module is never freed, and each address is given the signature the
        // Windows headers declare for that name.
        unsafe {
            let module = LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                return None;
            }
            macro_rules! find {
                ($name:literal, $kind:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(
                        GetProcAddress(module, concat!($name, "\0").as_ptr())?,
                    )
                };
            }
            Some(Api {
                open: find!("WlanOpenHandle", Open),
                close: find!("WlanCloseHandle", Close),
                enumerate: find!("WlanEnumInterfaces", Enumerate),
                query: find!("WlanQueryInterface", Query),
                free: find!("WlanFreeMemory", Free),
            })
        }
    }
}

/// The Wi-Fi networks joined now.
#[cfg(windows)]
fn read() -> (Access, Vec<Joined>) {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
    use windows_sys::Win32::NetworkManagement::WiFi::{
        wlan_interface_state_connected, wlan_intf_opcode_current_connection,
        WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
    };

    use std::mem::MaybeUninit;
    use std::ptr::NonNull;

    let mut joined = Vec::new();
    let Some(api) = wlan::api() else {
        return (Access::NoWifi, joined);
    };
    let (mut adapters, mut denied, mut failed) = (false, false, false);
    // SAFETY: the handle and every block the calls allocate are freed below,
    // the list's entries follow each other from `InterfaceInfo`, and a block
    // is read as a connection only when it is large enough to be one.
    unsafe {
        let mut version = 0;
        let mut handle: HANDLE = std::ptr::null_mut();
        if (api.open)(2, std::ptr::null(), &mut version, &mut handle) != 0 {
            return (Access::NoWifi, joined);
        }
        let mut list = MaybeUninit::<*mut WLAN_INTERFACE_INFO_LIST>::uninit();
        // A call that succeeds has set the pointer.
        let list = ((api.enumerate)(handle, std::ptr::null(), list.as_mut_ptr()) == 0)
            .then(|| NonNull::new(list.assume_init()))
            .flatten();
        if let Some(list) = list {
            let list = list.as_ptr();
            let interfaces = std::slice::from_raw_parts(
                (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>(),
                (*list).dwNumberOfItems as usize,
            );
            adapters = !interfaces.is_empty();
            for interface in interfaces {
                if interface.isState != wlan_interface_state_connected {
                    continue;
                }
                let mut size = 0;
                let mut data = MaybeUninit::<*mut core::ffi::c_void>::uninit();
                let code = (api.query)(
                    handle,
                    &interface.InterfaceGuid,
                    wlan_intf_opcode_current_connection,
                    std::ptr::null(),
                    &mut size,
                    data.as_mut_ptr(),
                    std::ptr::null_mut(),
                );
                let data = (code == 0)
                    .then(|| NonNull::new(data.assume_init()))
                    .flatten();
                let Some(data) = data.map(NonNull::as_ptr) else {
                    denied |= code == ERROR_ACCESS_DENIED;
                    failed = true;
                    continue;
                };
                if size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>() {
                    let now = &*data.cast::<WLAN_CONNECTION_ATTRIBUTES>();
                    let ssid = &now.wlanAssociationAttributes.dot11Ssid;
                    let len = (ssid.uSSIDLength as usize).min(ssid.ucSSID.len());
                    if len > 0 {
                        let security = &now.wlanSecurityAttributes;
                        joined.push(Joined {
                            ssid: ssid.ucSSID[..len].to_vec(),
                            secured: secured(
                                security.bSecurityEnabled != 0,
                                security.dot11AuthAlgorithm,
                            ),
                        });
                    }
                }
                (api.free)(data);
            }
            (api.free)(list.cast());
        }
        (api.close)(handle, std::ptr::null());
    }
    let access = match () {
        () if denied => Access::NeedsLocation,
        () if failed => Access::Unknown,
        () if !adapters => Access::NoWifi,
        () if joined.is_empty() => Access::NotConnected,
        () => Access::Read,
    };
    (access, joined)
}

/// The Wi-Fi networks joined now, from NetworkManager.
#[cfg(target_os = "linux")]
fn read() -> (Access, Vec<Joined>) {
    match networks() {
        Ok(found) => found,
        Err(zbus::Error::MethodError(name, ..))
            if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" =>
        {
            (Access::NoWifi, Vec::new())
        }
        Err(_) => (Access::Unknown, Vec::new()),
    }
}

#[cfg(target_os = "linux")]
fn networks() -> zbus::Result<(Access, Vec<Joined>)> {
    use zbus::blocking::{connection::Builder, Proxy};
    use zbus::zvariant::OwnedObjectPath;

    const MANAGER: &str = "org.freedesktop.NetworkManager";
    /// NM_DEVICE_TYPE_WIFI and NM_DEVICE_STATE_ACTIVATED.
    const WIFI: u32 = 2;
    const ACTIVATED: u32 = 100;

    let bus = Builder::system()?
        .method_timeout(Duration::from_secs(5))
        .build()?;
    let object = |path: OwnedObjectPath, kind: &str| {
        Proxy::new(&bus, MANAGER, path, format!("{MANAGER}{kind}"))
    };
    let manager = Proxy::new(&bus, MANAGER, "/org/freedesktop/NetworkManager", MANAGER)?;
    let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &())?;
    let switched_on: bool = manager.get_property("WirelessEnabled")?;
    let mut adapters = false;
    let mut joined = Vec::new();
    for path in devices {
        let device = object(path.clone(), ".Device")?;
        if device.get_property::<u32>("DeviceType")? != WIFI {
            continue;
        }
        adapters = true;
        if device.get_property::<u32>("State")? != ACTIVATED {
            continue;
        }
        let at: OwnedObjectPath =
            object(path, ".Device.Wireless")?.get_property("ActiveAccessPoint")?;
        // None while it changes from one to another.
        if at.as_str() == "/" {
            return Ok((Access::Unknown, Vec::new()));
        }
        let point = object(at, ".AccessPoint")?;
        let ssid: Vec<u8> = point.get_property("Ssid")?;
        if !ssid.is_empty() {
            let flags =
                point.get_property::<u32>("WpaFlags")? | point.get_property::<u32>("RsnFlags")?;
            joined.push(Joined {
                ssid,
                secured: proven(flags),
            });
        }
    }
    let access = if !adapters || !switched_on {
        Access::NoWifi
    } else if joined.is_empty() {
        Access::NotConnected
    } else {
        Access::Read
    };
    Ok((access, joined))
}

/// The same as `secured`, from what NetworkManager says of an access point:
/// a password (PSK or SAE) or a certificate (802.1X, also with Suite B). Not
/// OWE, which proves nothing.
#[cfg(any(target_os = "linux", test))]
fn proven(flags: u32) -> bool {
    flags & (0x100 | 0x200 | 0x400 | 0x2000) != 0
}

/// Whether both sides had to prove something: not open, not the old shared
/// key, and not encryption with no proof (OWE).
#[cfg(any(windows, test))]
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
    warned: Vec<Warned>,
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

/// Look now, for a user who is looking at the card.
#[tauri::command]
pub async fn wifi_check(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || look(&app))
        .await
        .map_err(|e| e.to_string())
}

/// Turning it off forgets the names.
#[tauri::command]
pub async fn wifi_set(app: AppHandle, on: bool) -> Result<(), String> {
    app.state::<PrefsState>().update(|p| p.wifi_watch = on)?;
    {
        let state = app.state::<WifiState>();
        let mut inner = state.lock();
        inner.access = Access::Unknown;
        inner.warned.clear();
        if !on {
            inner.known = Known::default();
            state.save(&inner)?;
        }
    }
    // At once, so that a refusal shows while the user is looking.
    wifi_check(app).await
}

/// The user expects this name without security too.
#[tauri::command]
pub fn wifi_trust(state: tauri::State<'_, WifiState>, key: String) -> Result<(), String> {
    let mut inner = state.lock();
    inner.trust(&key);
    state.save(&inner)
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
            ssid: ssid.as_bytes().to_vec(),
            secured,
        }]
    }

    /// The names told of.
    fn told(inner: &mut Inner, joined: &[Joined]) -> Vec<String> {
        let (warn, _) = inner.take(Access::Read, joined);
        warn.into_iter().map(|w| w.name).collect()
    }

    #[test]
    fn only_a_known_secured_name_without_security_is_warned_of() {
        let mut inner = Inner::default();
        // An open network never seen secured is just an open network.
        assert!(told(&mut inner, &on("cafe", false)).is_empty());
        assert!(inner.take(Access::Read, &on("home", true)).1, "to be saved");
        assert!(!inner.take(Access::Read, &on("home", true)).1);
        assert_eq!(told(&mut inner, &on("home", false)), ["home"]);
        assert!(told(&mut inner, &on("home", false)).is_empty(), "told once");
        // A look that could not read says nothing about having left.
        inner.take(Access::Unknown, &[]);
        assert!(told(&mut inner, &on("home", false)).is_empty());
        for gone in [Access::NotConnected, Access::NoWifi, Access::NeedsLocation] {
            inner.take(gone, &[]);
            assert!(inner.warned.is_empty(), "{gone:?}");
            assert_eq!(told(&mut inner, &on("home", false)), ["home"], "{gone:?}");
        }
    }

    #[test]
    fn an_expected_name_stays_expected_after_it_is_joined_secured_again() {
        let mut inner = Inner::default();
        told(&mut inner, &on("hotel", true));
        told(&mut inner, &on("hotel", false));
        inner.trust(&on("hotel", false)[0].key());
        assert!(inner.warned.is_empty());
        told(&mut inner, &on("hotel", true));
        assert!(told(&mut inner, &on("hotel", false)).is_empty());
    }

    #[test]
    fn names_that_only_read_alike_are_different_names() {
        let mut inner = Inner::default();
        let named = |byte, secured| {
            [Joined {
                ssid: vec![byte],
                secured,
            }]
        };
        told(&mut inner, &named(0xfe, true));
        assert!(told(&mut inner, &named(0xff, false)).is_empty());
        assert_eq!(told(&mut inner, &named(0xfe, false)).len(), 1);
    }

    #[test]
    fn the_names_kept_are_bounded_and_the_latest_stay() {
        let mut inner = Inner::default();
        told(&mut inner, &on("first", true));
        for i in 0..MOST_KNOWN {
            told(&mut inner, &on(&i.to_string(), true));
            told(&mut inner, &on("first", true));
        }
        assert_eq!(inner.known.secured.len(), MOST_KNOWN);
        assert_eq!(
            inner.known.secured.back(),
            Some(&on("first", true)[0].key())
        );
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

    #[test]
    fn an_access_point_is_secured_by_a_password_or_a_certificate() {
        // Open, OWE, and OWE beside an open network, each with its ciphers.
        for flags in [0, 0x88 | 0x800, 0x88 | 0x1000] {
            assert!(!proven(flags), "{flags:x}");
        }
        // PSK, 802.1X, SAE, PSK with SAE, and Suite B.
        for flags in [0x188, 0x288, 0x488, 0x588, 0x2000] {
            assert!(proven(flags), "{flags:x}");
        }
    }
}
