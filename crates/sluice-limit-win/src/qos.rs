//! Upload caps as Windows QoS policies, made through WMI.
//!
//! Each capped app has one policy on its path in the local computer store,
//! named after our group, so ours can be found again. Like the firewall rules,
//! nothing COM is kept between calls.

use std::time::Duration;

use sluice_core::{lower_path, AppId, Error, Result};
use windows::core::{w, IUnknown, Param, BSTR, PCWSTR};
use windows::Win32::Foundation::{ERROR_TIMEOUT, E_UNEXPECTED};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemContext, IWbemLocator, IWbemServices, WbemContext, WbemLocator,
    WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_CREATE_ONLY, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WBEM_S_TIMEDOUT,
};

use crate::com::Com;
use crate::deadline::Deadline;
use crate::each::each;

const NAMESPACE: &str = r"ROOT\StandardCimv2";
const CLASS: &str = "MSFT_NetQosPolicySettingData";
/// The local computer's own policies. They outlast a restart.
const STORE: &str = "localhost";
/// The highest there is, so another program's policy for the same app does
/// not win over the cap.
const PRECEDENCE: i32 = 255;
/// How long WMI may take to hand over the next object.
const WAIT_MS: i32 = 30_000;
/// How long a whole read may take. The app waits for it, and so does a change.
const READ_WAIT: Duration = Duration::from_secs(5);
/// How long a whole change may take.
const CHANGE_WAIT: Duration = Duration::from_secs(20);

const SCHEDULER_OFF: &str =
    "QoS Packet Scheduler is off on your network adapter, so upload caps do not work.";
const UNREADABLE: &str = "Sluice cannot read upload caps, so they may not work.";

/// The packet scheduler, which enforces caps.
const PACER: &str = "ms_pacer";
/// The Hyper-V virtual switch.
const SWITCH: &str = "vms_pp";

/// One policy of our group.
struct Policy {
    /// What WMI deletes it by.
    path: BSTR,
    name: String,
    /// The program it names, lower case like an [`AppId`].
    app: String,
    bits: u64,
}

fn backend(e: windows::core::Error) -> Error {
    Error::Backend(e.to_string())
}

/// The name of the policy for `app`. A hash, because a policy name cannot hold
/// a path, and FNV-1a, because it is the same in every build.
fn policy_name(group: &str, app: &AppId) -> String {
    let hash = app.0.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{group} cap {hash:016x}")
}

/// Whether a connected adapter has the packet scheduler switched off. One
/// given to a Hyper-V switch does not count: its traffic goes through the
/// switch's own adapter.
fn scheduler_off<S: AsRef<str>>(bindings: &[(S, S, bool)], up: &[S]) -> bool {
    let switched = |adapter: &str| {
        bindings
            .iter()
            .any(|(n, c, on)| *on && c.as_ref() == SWITCH && n.as_ref() == adapter)
    };
    bindings.iter().any(|(name, component, on)| {
        let name = name.as_ref();
        component.as_ref() == PACER
            && !on
            && up.iter().any(|u| u.as_ref() == name)
            && !switched(name)
    })
}

/// `why`, when it has not just been said.
fn news(logged: &mut Option<String>, why: Option<String>) -> Option<String> {
    let new = why.clone().filter(|_| why != *logged);
    *logged = why;
    new
}

/// Let calls on a WMI proxy act as the caller. The setting belongs to the
/// interface pointer passed, so pass the one that will be called.
fn blanket(proxy: impl Param<IUnknown>) -> windows::core::Result<()> {
    // SAFETY: a live proxy, given the settings WMI asks its clients to use.
    unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

/// A property, or `None` when it cannot be read.
fn get(object: &IWbemClassObject, name: PCWSTR) -> Option<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: a live object and an empty VARIANT that owns what it is given.
    unsafe { object.Get(name, 0, &mut value, None, None) }.ok()?;
    Some(value)
}

fn text(object: &IWbemClassObject, name: PCWSTR) -> Option<String> {
    let value = get(object, name)?;
    BSTR::try_from(&value).ok().map(|s| s.to_string())
}

/// A connection to the networking classes of WMI.
struct Wmi {
    services: IWbemServices,
    /// Says which policy store a call is about.
    store: IWbemContext,
}

impl Wmi {
    fn connect() -> windows::core::Result<Self> {
        // SAFETY: registered in-process classes and calls on their interfaces,
        // with owned strings.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let none = BSTR::new();
            let services = locator.ConnectServer(
                &BSTR::from(NAMESPACE),
                &none,
                &none,
                &none,
                // Without it, connecting to a broken WMI need never return.
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &none,
                None,
            )?;
            blanket(&services)?;
            let store: IWbemContext = CoCreateInstance(&WbemContext, None, CLSCTX_INPROC_SERVER)?;
            store.SetValue(w!("PolicyStore"), 0, &VARIANT::from(STORE))?;
            Ok(Self { services, store })
        }
    }

    /// Every instance of `class`.
    fn instances(
        &self,
        class: &str,
        context: Option<&IWbemContext>,
    ) -> windows::core::Result<Vec<IWbemClassObject>> {
        let mut all = Vec::new();
        // SAFETY: calls on live interfaces; `Next` writes at most one object
        // into the one slot it is given.
        unsafe {
            let found = self.services.CreateInstanceEnum(
                &BSTR::from(class),
                WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_FORWARD_ONLY.0 | WBEM_FLAG_RETURN_IMMEDIATELY.0),
                context,
            )?;
            blanket(&found)?;
            loop {
                let mut next = [None];
                let mut count = 0;
                let status = found.Next(WAIT_MS, &mut next, &mut count);
                status.ok()?;
                if status.0 == WBEM_S_TIMEDOUT.0 {
                    return Err(ERROR_TIMEOUT.to_hresult().into());
                }
                match next[0].take() {
                    Some(object) if count == 1 => all.push(object),
                    _ => break,
                }
            }
        }
        Ok(all)
    }

    /// The policies of `group`.
    fn ours(&self, group: &str) -> windows::core::Result<Vec<Policy>> {
        let prefix = format!("{group} cap ");
        let found = self.instances(CLASS, Some(&self.store))?;
        Ok(found
            .iter()
            .filter_map(|object| {
                let name = text(object, w!("Name"))?;
                if !name.starts_with(&prefix) {
                    return None;
                }
                let bits = get(object, w!("ThrottleRateAction"));
                Some(Policy {
                    path: BSTR::from(text(object, w!("__RELPATH"))?.as_str()),
                    app: lower_path(&text(object, w!("AppPathNameMatchCondition"))?),
                    bits: bits.and_then(|v| u64::try_from(&v).ok()).unwrap_or(0),
                    name,
                })
            })
            .collect())
    }

    /// Delete the policies of `group` that are `wanted`, and say how many.
    fn delete(
        &self,
        group: &str,
        wanted: impl Fn(&Policy) -> bool,
    ) -> windows::core::Result<usize> {
        let ours = self.ours(group)?;
        each(ours.iter().filter(|p| wanted(p)), |policy| {
            // SAFETY: a call on a live interface, naming one instance.
            unsafe {
                self.services.DeleteInstance(
                    &policy.path,
                    WBEM_GENERIC_FLAG_TYPE(0),
                    &self.store,
                    None,
                )
            }
        })
    }

    fn create(&self, name: &str, app: &AppId, bits: u64) -> windows::core::Result<()> {
        // SAFETY: calls on live interfaces; each VARIANT outlives its call.
        unsafe {
            let mut class = None;
            self.services.GetObject(
                &BSTR::from(CLASS),
                WBEM_GENERIC_FLAG_TYPE(0),
                &self.store,
                Some(&mut class),
                None,
            )?;
            let class: IWbemClassObject =
                class.ok_or_else(|| windows::core::Error::from(E_UNEXPECTED))?;
            let policy = class.SpawnInstance(0)?;
            // WMI takes a 64-bit number as text.
            for (property, value) in [
                (w!("Name"), VARIANT::from(name)),
                (
                    w!("AppPathNameMatchCondition"),
                    VARIANT::from(app.0.as_str()),
                ),
                (
                    w!("ThrottleRateAction"),
                    VARIANT::from(bits.to_string().as_str()),
                ),
                (w!("Precedence"), VARIANT::from(PRECEDENCE)),
            ] {
                policy.Put(property, 0, &value, 0)?;
            }
            self.services.PutInstance(
                &policy,
                WBEM_GENERIC_FLAG_TYPE(WBEM_FLAG_CREATE_ONLY.0),
                &self.store,
                None,
            )
        }
    }
}

/// The upload caps of one group.
#[derive(Debug)]
pub(crate) struct Qos {
    group: String,
    deadline: Deadline,
    /// Why caps could not be read, as last logged.
    logged: Option<String>,
}

impl Qos {
    pub fn new(group: &str) -> Self {
        Self {
            group: group.to_owned(),
            deadline: Deadline::default(),
            logged: None,
        }
    }

    /// Run `work` against WMI, and stop waiting after `wait`. A change that
    /// runs out of time may still happen, and the next read shows it.
    fn with_wmi<T: Send + 'static>(
        &self,
        wait: Duration,
        work: impl FnOnce(&Wmi) -> windows::core::Result<T> + Send + 'static,
    ) -> Result<T> {
        self.deadline
            .run(wait, move || {
                let _com = Com::new();
                Wmi::connect().and_then(|wmi| work(&wmi)).map_err(backend)
            })
            .unwrap_or_else(|| Err(Error::Backend("Windows did not answer in time".into())))
    }

    /// Cap `app` at `up_bps` bytes per second, in place of any cap it has.
    pub fn set(&self, app: &AppId, up_bps: u64) -> Result<()> {
        let name = policy_name(&self.group, app);
        let (group, app) = (self.group.clone(), app.clone());
        self.with_wmi(CHANGE_WAIT, move |wmi| {
            wmi.delete(&group, |p| p.app == app.0 || p.name == name)?;
            wmi.create(&name, &app, up_bps.saturating_mul(8))
        })
    }

    /// Lift the cap on `app`. A missing one is not an error.
    pub fn remove(&self, app: &AppId) -> Result<()> {
        let name = policy_name(&self.group, app);
        let (group, app) = (self.group.clone(), app.clone());
        self.with_wmi(CHANGE_WAIT, move |wmi| {
            wmi.delete(&group, |p| p.app == app.0 || p.name == name)
        })
        .map(|_| ())
    }

    /// Every cap, in bytes per second.
    pub fn caps(&mut self) -> Result<Vec<(AppId, u64)>> {
        let group = self.group.clone();
        let caps = self.with_wmi(READ_WAIT, move |wmi| {
            Ok(wmi
                .ours(&group)?
                .into_iter()
                .map(|p| (AppId(p.app), p.bits / 8))
                .collect())
        });
        self.note(caps.as_ref().err().map(ToString::to_string));
        caps
    }

    /// Log why caps could not be read, once for each new reason: they are read
    /// every few seconds.
    fn note(&mut self, why: Option<String>) {
        if let Some(e) = news(&mut self.logged, why) {
            tracing::warn!(error = %e, "could not read the upload caps");
        }
    }

    /// Delete every cap of the group, and say how many there were.
    pub fn remove_all(&self) -> Result<usize> {
        let group = self.group.clone();
        self.with_wmi(CHANGE_WAIT, move |wmi| wmi.delete(&group, |_| true))
    }

    /// Why a cap would have no effect on this PC now.
    pub fn problem(&mut self) -> Option<String> {
        let group = self.group.clone();
        let read = move |wmi: &Wmi| -> windows::core::Result<Option<&'static str>> {
            wmi.ours(&group)?;
            let bindings: Vec<(String, String, bool)> = wmi
                .instances("MSFT_NetAdapterBindingSettingData", None)?
                .iter()
                .filter_map(|b| {
                    let on = bool::try_from(&get(b, w!("Enabled"))?).ok()?;
                    Some((text(b, w!("Name"))?, text(b, w!("ComponentID"))?, on))
                })
                .collect();
            let up: Vec<String> = wmi
                .instances("MSFT_NetAdapter", None)?
                .iter()
                .filter(|a| {
                    get(a, w!("InterfaceOperationalStatus")).and_then(|v| u32::try_from(&v).ok())
                        == Some(1)
                })
                .filter_map(|a| text(a, w!("Name")))
                .collect();
            Ok(scheduler_off(&bindings, &up).then_some(SCHEDULER_OFF))
        };
        let (problem, why) = match self.with_wmi(READ_WAIT, read) {
            Ok(problem) => (problem, None),
            Err(e) => (Some(UNREADABLE), Some(e.to_string())),
        };
        self.note(why);
        problem.map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{app, elevated_or_skip, group};

    fn qos(label: &str) -> Qos {
        Qos::new(&group(label))
    }

    #[test]
    fn policy_names_are_stable_and_belong_to_one_group() {
        let a = policy_name("Sluice", &app());
        assert_eq!(a, policy_name("Sluice", &app()));
        assert!(a.starts_with("Sluice cap ") && !a.contains('\\'));
        assert!(!policy_name("Sluice (dev)", &app()).starts_with("Sluice cap "));
    }

    #[test]
    fn a_reason_is_logged_once_until_it_changes() {
        let mut logged = None;
        let mut say = |why: Option<&str>| news(&mut logged, why.map(str::to_owned)).is_some();
        assert!(say(Some("a")));
        assert!(!say(Some("a")));
        assert!(say(Some("b")));
        assert!(!say(None));
        assert!(say(Some("b")));
    }

    #[test]
    fn a_connected_adapter_without_the_scheduler_is_a_problem() {
        let off = [("Wi-Fi", PACER, false), ("Ethernet", PACER, true)];
        assert!(scheduler_off(&off, &["Wi-Fi"]));
        assert!(!scheduler_off(&off, &["Ethernet"]));
        assert!(!scheduler_off(&off, &[]));
    }

    #[test]
    fn an_adapter_given_to_a_virtual_switch_is_not_a_problem() {
        // Its traffic goes through the vEthernet adapter, which has a
        // scheduler of its own.
        let switch = [
            ("Ethernet", PACER, false),
            ("Ethernet", "vms_pp", true),
            ("vEthernet", PACER, true),
        ];
        assert!(!scheduler_off(&switch, &["Ethernet", "vEthernet"]));
        // A switch that is installed and not bound here excuses nothing.
        let unbound = [("Wi-Fi", PACER, false), ("Wi-Fi", "vms_pp", false)];
        assert!(scheduler_off(&unbound, &["Wi-Fi"]));
    }

    #[test]
    fn reading_caps_needs_no_admin() {
        let mut qos = qos("read");
        let start = std::time::Instant::now();
        assert_eq!(qos.caps().unwrap(), Vec::new());
        println!("caps read in {:?}", start.elapsed());
        qos.remove(&app()).unwrap(); // removing a missing cap is fine
        let start = std::time::Instant::now();
        let problem = qos.problem();
        println!("problem {problem:?} in {:?}", start.elapsed());
    }

    #[test]
    fn a_cap_appears_changes_and_goes_away() {
        if !elevated_or_skip() {
            return;
        }
        let mut qos = qos("cap");
        let app = app();
        qos.set(&app, 8_000).unwrap();
        assert_eq!(qos.caps().unwrap(), vec![(app.clone(), 8_000)]);
        qos.set(&app, 125_001).unwrap(); // one policy, at the new rate
        assert_eq!(qos.caps().unwrap(), vec![(app.clone(), 125_001)]);
        qos.remove(&app).unwrap();
        assert!(qos.caps().unwrap().is_empty());
    }

    #[test]
    fn one_group_never_removes_the_caps_of_another() {
        if !elevated_or_skip() {
            return;
        }
        let mut real = qos("real-cap");
        let other = qos("other-cap");
        let app = app();
        real.set(&app, 125_000).unwrap();
        other.set(&app, 250_000).unwrap();
        other.remove(&app).unwrap();
        assert_eq!(real.caps().unwrap(), vec![(app, 125_000)]);
        assert_eq!(real.remove_all().unwrap(), 1);
    }
}
