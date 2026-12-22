//! Blocking with Windows Firewall rules.
//!
//! Each blocked app has an inbound and an outbound block rule on its path, in
//! one rule group, so ours can be found again. COM is set up inside each call
//! and no COM pointer is kept, so the limiter can move between threads.

use std::collections::{BTreeMap, BTreeSet};

use sluice_core::{lower_path, AppId, Error, Lockdown, Result};
use windows::core::HRESULT;
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwProducts, INetFwRule, INetFwRules, NetFwPolicy2, NetFwProducts, NetFwRule,
    NET_FW_ACTION_BLOCK, NET_FW_MODIFY_STATE_GP_OVERRIDE, NET_FW_PROFILE2_ALL,
    NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC,
    NET_FW_RULE_CATEGORY_FIREWALL, NET_FW_RULE_DIRECTION, NET_FW_RULE_DIR_IN, NET_FW_RULE_DIR_OUT,
};
use windows::Win32::System::Com::{CoCreateInstance, IDispatch, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{
    IEnumVARIANT, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::Variant::{
    VARENUM, VARIANT, VT_ARRAY, VT_DISPATCH, VT_EMPTY, VT_I4, VT_VARIANT,
};

use crate::com::Com;
use crate::each::each;

const OFF: &str = "Windows Firewall is off, so blocks do not work.";
/// The Win32 code for a rule name that is not there.
const FILE_NOT_FOUND: u32 = 2;
const MANAGED: &str =
    "A policy or another product controls Windows Firewall, so blocks do not work.";
const UNREADABLE: &str = "Sluice cannot read Windows Firewall, so blocks may not work.";

/// The block rules of one group.
#[derive(Debug)]
pub(crate) struct Firewall {
    group: String,
}

/// One rule of our group.
struct Ours {
    name: BSTR,
    /// The program it names, lower case like an [`AppId`].
    app: String,
    direction: NET_FW_RULE_DIRECTION,
    /// Enabled and blocking.
    blocks: bool,
}

fn backend(e: windows::core::Error) -> Error {
    Error::Backend(e.to_string())
}

fn policy() -> windows::core::Result<INetFwPolicy2> {
    // SAFETY: a registered in-process class, asked for its own interface.
    unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }
}

/// The rules in `group`.
fn ours(rules: &INetFwRules, group: &str) -> windows::core::Result<Vec<Ours>> {
    let mut found = Vec::new();
    // SAFETY: plain COM calls on live interfaces; `next` hands over one owned
    // VARIANT at a time, and it holds an IDispatch only when `vt` says so.
    unsafe {
        let all: IEnumVARIANT = rules._NewEnum()?.cast()?;
        loop {
            let mut next = [VARIANT::default()];
            let mut fetched = 0;
            all.Next(&mut next, &mut fetched).ok()?;
            if fetched == 0 {
                break;
            }
            let value = &next[0].Anonymous.Anonymous;
            if value.vt != VT_DISPATCH {
                continue;
            }
            let dispatch: Option<IDispatch> = (*value.Anonymous.pdispVal).clone();
            let Some(dispatch) = dispatch else {
                continue;
            };
            let rule: INetFwRule = dispatch.cast()?;
            if rule.Grouping()? != *group {
                continue;
            }
            found.push(Ours {
                name: rule.Name()?,
                app: lower_path(&rule.ApplicationName()?.to_string()),
                direction: rule.Direction()?,
                blocks: rule.Enabled()?.as_bool() && rule.Action()? == NET_FW_ACTION_BLOCK,
            });
        }
    }
    Ok(found)
}

fn lockdown_name(group: &str, word: &str) -> String {
    format!("{group} lockdown {word}")
}

fn lockdown_of(inbound: bool, outbound: bool) -> Lockdown {
    match (inbound, outbound) {
        (true, true) => Lockdown::On,
        (false, false) => Lockdown::Off,
        _ => Lockdown::Partial,
    }
}

/// Apps with a working block in both directions.
fn complete(rules: &[Ours]) -> Vec<AppId> {
    let mut seen: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    // A rule that names no program is the lockdown, not an app's block.
    for rule in rules.iter().filter(|r| r.blocks && !r.app.is_empty()) {
        let entry = seen.entry(&rule.app).or_default();
        entry.0 |= rule.direction == NET_FW_RULE_DIR_IN;
        entry.1 |= rule.direction == NET_FW_RULE_DIR_OUT;
    }
    seen.into_iter()
        .filter(|(_, (inbound, outbound))| *inbound && *outbound)
        .map(|(app, _)| AppId(app.to_owned()))
        .collect()
}

/// Whether a product's rule categories, as it registered them, include the
/// firewall itself. `None` when the value is not one this can read.
fn holds_firewall(categories: &VARIANT) -> Option<bool> {
    // SAFETY: the tag says which member of the union is set. Indexes are within
    // the array's bounds, and each element is read as its own type.
    unsafe {
        let value = &categories.Anonymous.Anonymous;
        if value.vt == VT_EMPTY {
            return Some(false);
        }
        let element = VARENUM(value.vt.0 & !VT_ARRAY.0);
        if value.vt.0 & VT_ARRAY.0 == 0 || (element != VT_VARIANT && element != VT_I4) {
            return None;
        }
        let array = value.Anonymous.parray;
        let low = SafeArrayGetLBound(array, 1).ok()?;
        let high = SafeArrayGetUBound(array, 1).ok()?;
        for index in low..=high {
            let category = if element == VT_I4 {
                let mut number = 0i32;
                SafeArrayGetElement(array, &index, (&raw mut number).cast()).ok()?;
                number
            } else {
                let mut item = VARIANT::default();
                SafeArrayGetElement(array, &index, (&raw mut item).cast()).ok()?;
                let item = &item.Anonymous.Anonymous;
                if item.vt != VT_I4 {
                    return None;
                }
                item.Anonymous.lVal
            };
            if category == NET_FW_RULE_CATEGORY_FIREWALL.0 {
                return Some(true);
            }
        }
        Some(false)
    }
}

/// The problem with the registered firewall products, if one has taken the
/// rules over from Windows Firewall. Windows then does not enforce ours.
fn replaced() -> windows::core::Result<Option<&'static str>> {
    // SAFETY: a registered in-process class and reads on its interfaces.
    unsafe {
        let products: INetFwProducts =
            CoCreateInstance(&NetFwProducts, None, CLSCTX_INPROC_SERVER)?;
        for index in 0..products.Count()? {
            match holds_firewall(&products.Item(index)?.RuleCategories()?) {
                Some(true) => return Ok(Some(MANAGED)),
                Some(false) => {}
                None => return Ok(Some(UNREADABLE)),
            }
        }
    }
    Ok(None)
}

impl Firewall {
    pub fn new(group: &str) -> Self {
        Self {
            group: group.to_owned(),
        }
    }

    /// Delete every rule in the group, and say how many there were.
    pub fn remove_all(&self) -> Result<usize> {
        self.delete(|_| true)
    }

    /// Block `app` in both directions, or leave it as it was.
    pub fn block(&self, app: &AppId) -> Result<()> {
        if app.0.is_empty() {
            return Err(Error::Backend("no program to block".to_owned()));
        }
        if self.blocked()?.contains(app) {
            return Ok(());
        }
        // Half a block, or a rule someone switched off: start again.
        self.unblock(app)?;
        let added = self.add(Some(app), true);
        if added.is_err() {
            // Do not leave one direction blocked behind a failed change.
            let _ = self.unblock(app);
        }
        added
    }

    /// Lift the block on `app`. A missing one is not an error.
    pub fn unblock(&self, app: &AppId) -> Result<()> {
        // No name would match the lockdown rules.
        if app.0.is_empty() {
            return Ok(());
        }
        self.delete(|r| r.app == app.0).map(|_| ())
    }

    /// Apps with a working block in both directions.
    pub fn blocked(&self) -> Result<Vec<AppId>> {
        let _com = Com::new();
        // SAFETY: COM calls on live interfaces.
        let rules = || ours(&unsafe { policy()?.Rules()? }, &self.group);
        rules().map(|found| complete(&found)).map_err(backend)
    }

    /// Every app with a rule of ours, working or not.
    pub fn owned(&self) -> Result<Vec<AppId>> {
        let _com = Com::new();
        // SAFETY: COM calls on live interfaces.
        let rules = || ours(&unsafe { policy()?.Rules()? }, &self.group);
        let found = rules().map_err(backend)?;
        let apps: BTreeSet<String> = found
            .into_iter()
            .map(|r| r.app)
            .filter(|app| !app.is_empty())
            .collect();
        Ok(apps.into_iter().map(AppId).collect())
    }

    fn delete(&self, wanted: impl Fn(&Ours) -> bool) -> Result<usize> {
        let _com = Com::new();
        let go = || -> windows::core::Result<usize> {
            // SAFETY: COM calls on live interfaces.
            let rules = unsafe { policy()?.Rules()? };
            let ours = ours(&rules, &self.group)?;
            each(ours.iter().filter(|r| wanted(r)), |rule| {
                // SAFETY: as above; `Remove` takes one rule of that name.
                unsafe { rules.Remove(&rule.name) }
            })
        };
        go().map_err(backend)
    }

    /// Block every program in both directions, or lift that. Windows lets a
    /// block win over any rule that allows, so nothing is excepted.
    pub fn lockdown(&self, on: bool) -> Result<()> {
        if on && self.lockdown_state()? == Lockdown::On {
            return Ok(());
        }
        self.delete(|r| r.app.is_empty())?;
        if !on {
            return Ok(());
        }
        let added = self.add(None, true);
        if added.is_err() {
            let _ = self.delete(|r| r.app.is_empty());
        }
        added
    }

    /// Which directions the lockdown rules block. Asked for by name, so it is
    /// cheap, and it needs no admin.
    pub fn lockdown_state(&self) -> Result<Lockdown> {
        let _com = Com::new();
        let read = || -> windows::core::Result<Lockdown> {
            // SAFETY: COM calls on live interfaces, with owned strings.
            unsafe {
                let rules = policy()?.Rules()?;
                let blocks = |word: &str| -> windows::core::Result<bool> {
                    let name = BSTR::from(lockdown_name(&self.group, word).as_str());
                    match rules.Item(&name) {
                        Ok(rule) => Ok(rule.Grouping()? == *self.group
                            && rule.Enabled()?.as_bool()
                            && rule.Action()? == NET_FW_ACTION_BLOCK),
                        Err(e) if e.code() == HRESULT::from_win32(FILE_NOT_FOUND) => Ok(false),
                        Err(e) => Err(e),
                    }
                };
                Ok(lockdown_of(blocks("in")?, blocks("out")?))
            }
        };
        read().map_err(backend)
    }

    /// The pair of block rules for `app`, or with no app for every program.
    fn add(&self, app: Option<&AppId>, enabled: bool) -> Result<()> {
        let _com = Com::new();
        let go = || -> windows::core::Result<()> {
            // SAFETY: COM calls on live interfaces, with owned strings.
            unsafe {
                let rules = policy()?.Rules()?;
                for (word, direction) in [("out", NET_FW_RULE_DIR_OUT), ("in", NET_FW_RULE_DIR_IN)]
                {
                    let rule: INetFwRule =
                        CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                    let name = match app {
                        Some(app) => format!("{} block {word}: {}", self.group, app.0),
                        None => lockdown_name(&self.group, word),
                    };
                    rule.SetName(&BSTR::from(name.as_str()))?;
                    rule.SetGrouping(&BSTR::from(self.group.as_str()))?;
                    if let Some(app) = app {
                        rule.SetApplicationName(&BSTR::from(app.0.as_str()))?;
                    }
                    rule.SetDirection(direction)?;
                    rule.SetAction(NET_FW_ACTION_BLOCK)?;
                    rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                    rule.SetEnabled(VARIANT_BOOL::from(enabled))?;
                    rules.Add(&rule)?;
                }
            }
            Ok(())
        };
        go().map_err(backend)
    }

    /// Why a block would have no effect on this PC now.
    pub fn problem(&self) -> Option<String> {
        let _com = Com::new();
        let read = || -> windows::core::Result<Option<&'static str>> {
            // SAFETY: COM property reads on a live interface.
            unsafe {
                let policy = policy()?;
                let active = policy.CurrentProfileTypes()?;
                for profile in [
                    NET_FW_PROFILE2_DOMAIN,
                    NET_FW_PROFILE2_PRIVATE,
                    NET_FW_PROFILE2_PUBLIC,
                ] {
                    if active & profile.0 != 0 && !policy.get_FirewallEnabled(profile)?.as_bool() {
                        return Ok(Some(OFF));
                    }
                }
                // Group Policy overriding local rules. "All inbound blocked"
                // is not a problem: that only blocks more.
                if policy.LocalPolicyModifyState()? == NET_FW_MODIFY_STATE_GP_OVERRIDE {
                    return Ok(Some(MANAGED));
                }
                replaced()
            }
        };
        read().unwrap_or(Some(UNREADABLE)).map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{app, elevated_or_skip, group};
    use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};

    /// A group of this test's own, so real rules are never touched.
    fn firewall(label: &str) -> Firewall {
        Firewall::new(&group(label))
    }

    /// What a product registers: an array of `values`, as `element` variants.
    fn categories(element: VARENUM, values: &[i32]) -> VARIANT {
        // SAFETY: a new vector of `values.len()` elements of `element`, filled
        // within bounds with values of that type, then owned by the VARIANT.
        unsafe {
            let array = SafeArrayCreateVector(element, 0, values.len() as u32);
            assert!(!array.is_null());
            for (i, &value) in values.iter().enumerate() {
                let index = i as i32;
                if element == VT_VARIANT {
                    let item = VARIANT::from(value);
                    SafeArrayPutElement(array, &index, std::ptr::from_ref(&item).cast()).unwrap();
                } else {
                    SafeArrayPutElement(array, &index, std::ptr::from_ref(&value).cast()).unwrap();
                }
            }
            let mut held = VARIANT::default();
            let inner = &mut *held.Anonymous.Anonymous;
            inner.vt = VARENUM(VT_ARRAY.0 | element.0);
            inner.Anonymous.parray = array;
            held
        }
    }

    #[test]
    fn a_product_that_owns_the_firewall_category_is_seen() {
        let firewall = NET_FW_RULE_CATEGORY_FIREWALL.0;
        for element in [VT_VARIANT, VT_I4] {
            assert_eq!(
                holds_firewall(&categories(element, &[0, firewall])),
                Some(true)
            );
            assert_eq!(holds_firewall(&categories(element, &[0, 1])), Some(false));
            assert_eq!(holds_firewall(&categories(element, &[])), Some(false));
        }
        assert_eq!(holds_firewall(&VARIANT::default()), Some(false));
        assert_eq!(holds_firewall(&VARIANT::from(firewall)), None);
    }

    #[test]
    fn half_a_block_is_owned_but_not_applied() {
        if !elevated_or_skip() {
            return;
        }
        let firewall = firewall("half");
        let app = app();
        firewall.block(&app).unwrap();
        firewall
            .delete(|r| r.direction == NET_FW_RULE_DIR_IN)
            .unwrap();
        assert!(firewall.blocked().unwrap().is_empty());
        assert_eq!(firewall.owned().unwrap(), vec![app.clone()]);
        firewall.unblock(&app).unwrap();
        assert!(firewall.owned().unwrap().is_empty());
    }

    #[test]
    fn one_group_never_removes_the_rules_of_another() {
        if !elevated_or_skip() {
            return;
        }
        let real = firewall("real");
        let other = firewall("other");
        let app = app();
        real.block(&app).unwrap();
        other.block(&app).unwrap();
        other.unblock(&app).unwrap();
        assert_eq!(real.blocked().unwrap(), vec![app]);
        assert_eq!(real.remove_all().unwrap(), 2);
    }

    #[test]
    fn a_lockdown_rule_is_never_taken_for_an_apps() {
        if !elevated_or_skip() {
            return;
        }
        let firewall = firewall("lockdown");
        // Switched off: a test must not cut the machine that runs it.
        firewall.add(None, false).unwrap();
        assert_eq!(firewall.lockdown_state().unwrap(), Lockdown::Off);
        assert!(firewall.blocked().unwrap().is_empty());
        assert!(firewall.owned().unwrap().is_empty());
        assert_eq!(firewall.remove_all().unwrap(), 2);
    }

    #[test]
    fn rules_that_name_no_program_are_no_apps_block() {
        let rule = |direction| Ours {
            name: BSTR::new(),
            app: String::new(),
            direction,
            blocks: true,
        };
        let both = [rule(NET_FW_RULE_DIR_IN), rule(NET_FW_RULE_DIR_OUT)];
        assert!(complete(&both).is_empty());
        assert_eq!(lockdown_of(true, true), Lockdown::On);
        assert_eq!(lockdown_of(false, true), Lockdown::Partial);
        assert_eq!(lockdown_of(true, false), Lockdown::Partial);
        assert_eq!(lockdown_of(false, false), Lockdown::Off);
    }

    #[test]
    fn reading_the_rules_needs_no_admin() {
        let firewall = firewall("read");
        assert_eq!(firewall.blocked().unwrap(), Vec::new());
        firewall.unblock(&app()).unwrap(); // removing a missing rule is fine
        assert_eq!(firewall.lockdown_state().unwrap(), Lockdown::Off);
        let _ = firewall.problem();
    }
}
