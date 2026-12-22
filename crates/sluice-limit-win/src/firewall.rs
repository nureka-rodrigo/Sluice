//! Blocking with Windows Firewall rules.
//!
//! Each blocked app has an inbound and an outbound block rule on its path, in
//! one rule group, so ours can be found again. COM is set up inside each call
//! and no COM pointer is kept, so the limiter can move between threads.

use std::collections::{BTreeMap, BTreeSet};

use sluice_core::{
    lower_path, AppId, Applied, Error, LimitRule, Limiter, LimiterCaps, Problems, Result,
};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::NetworkManagement::WindowsFirewall::{
    INetFwPolicy2, INetFwProducts, INetFwRule, INetFwRules, NetFwPolicy2, NetFwProducts, NetFwRule,
    NET_FW_ACTION_BLOCK, NET_FW_MODIFY_STATE_GP_OVERRIDE, NET_FW_PROFILE2_ALL,
    NET_FW_PROFILE2_DOMAIN, NET_FW_PROFILE2_PRIVATE, NET_FW_PROFILE2_PUBLIC,
    NET_FW_RULE_CATEGORY_FIREWALL, NET_FW_RULE_DIRECTION, NET_FW_RULE_DIR_IN, NET_FW_RULE_DIR_OUT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Ole::{
    IEnumVARIANT, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::System::Variant::{
    VARENUM, VARIANT, VT_ARRAY, VT_DISPATCH, VT_EMPTY, VT_I4, VT_VARIANT,
};

/// The rule group of the installed service.
const GROUP: &str = "Sluice";

const OFF: &str = "Windows Firewall is off, so blocks do not work.";
const MANAGED: &str =
    "A policy or another product controls Windows Firewall, so blocks do not work.";
const UNREADABLE: &str = "Sluice cannot read Windows Firewall, so blocks may not work.";

/// Blocks apps with Windows Firewall rules.
#[derive(Debug)]
pub struct WindowsLimiter {
    group: String,
}

/// COM, for as long as this lives. Declare it before any COM pointer, so the
/// pointers are released first.
struct Com {
    uninitialize: bool,
}

impl Com {
    fn new() -> Self {
        // SAFETY: no reserved pointer; balanced by `drop` when it succeeds. A
        // thread already set up another way is used as it is.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            uninitialize: result.is_ok(),
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: pairs with the successful CoInitializeEx in `new`.
            unsafe { CoUninitialize() }
        }
    }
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

/// Apps with a working block in both directions.
fn complete(rules: &[Ours]) -> Vec<AppId> {
    let mut seen: BTreeMap<&str, (bool, bool)> = BTreeMap::new();
    for rule in rules.iter().filter(|r| r.blocks) {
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

impl WindowsLimiter {
    pub fn new() -> Self {
        Self::with_group(GROUP)
    }

    /// Keep rules in another group. Tests use this to stay away from real ones.
    pub fn with_group(group: &str) -> Self {
        Self {
            group: group.to_owned(),
        }
    }

    /// Delete every rule in the group, and say how many there were.
    pub fn remove_all(&mut self) -> Result<usize> {
        self.delete(|_| true)
    }

    fn delete(&self, wanted: impl Fn(&Ours) -> bool) -> Result<usize> {
        let _com = Com::new();
        let go = || -> windows::core::Result<usize> {
            // SAFETY: COM calls on live interfaces.
            let rules = unsafe { policy()?.Rules()? };
            let mut removed = 0;
            for rule in ours(&rules, &self.group)?.iter().filter(|r| wanted(r)) {
                // SAFETY: as above; `Remove` takes one rule of that name.
                unsafe { rules.Remove(&rule.name)? };
                removed += 1;
            }
            Ok(removed)
        };
        go().map_err(backend)
    }

    fn add(&self, app: &AppId) -> Result<()> {
        let _com = Com::new();
        let go = || -> windows::core::Result<()> {
            // SAFETY: COM calls on live interfaces, with owned strings.
            unsafe {
                let rules = policy()?.Rules()?;
                for (word, direction) in [("out", NET_FW_RULE_DIR_OUT), ("in", NET_FW_RULE_DIR_IN)]
                {
                    let rule: INetFwRule =
                        CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                    let name = format!("{} block {word}: {}", self.group, app.0);
                    rule.SetName(&BSTR::from(name.as_str()))?;
                    rule.SetGrouping(&BSTR::from(self.group.as_str()))?;
                    rule.SetApplicationName(&BSTR::from(app.0.as_str()))?;
                    rule.SetDirection(direction)?;
                    rule.SetAction(NET_FW_ACTION_BLOCK)?;
                    rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                    rule.SetEnabled(VARIANT_BOOL::from(true))?;
                    rules.Add(&rule)?;
                }
            }
            Ok(())
        };
        go().map_err(backend)
    }
}

impl Default for WindowsLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl Limiter for WindowsLimiter {
    fn capabilities(&self) -> LimiterCaps {
        LimiterCaps {
            upload: false,
            download: false,
            block: true,
        }
    }

    fn apply(&mut self, rule: &LimitRule) -> Result<()> {
        if rule.up_bps.is_some() || rule.down_bps.is_some() {
            return Err(Error::Unsupported("upload caps are not supported yet"));
        }
        if !rule.blocked {
            return self.remove(&rule.app);
        }
        if self.applied()?.iter().any(|a| a.app == rule.app) {
            return Ok(());
        }
        // Half a block, or a rule someone switched off: start again.
        self.remove(&rule.app)?;
        let added = self.add(&rule.app);
        if added.is_err() {
            // Do not leave one direction blocked behind a failed change.
            let _ = self.remove(&rule.app);
        }
        added
    }

    fn remove(&mut self, app: &AppId) -> Result<()> {
        self.delete(|r| r.app == app.0).map(|_| ())
    }

    fn applied(&mut self) -> Result<Vec<Applied>> {
        let _com = Com::new();
        // SAFETY: COM calls on live interfaces.
        let rules = || ours(&unsafe { policy()?.Rules()? }, &self.group);
        let blocked = |app| Applied {
            app,
            blocked: true,
            up_bps: None,
        };
        rules()
            .map(|found| complete(&found).into_iter().map(blocked).collect())
            .map_err(backend)
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        let _com = Com::new();
        // SAFETY: COM calls on live interfaces.
        let rules = || ours(&unsafe { policy()?.Rules()? }, &self.group);
        let found = rules().map_err(backend)?;
        let apps: BTreeSet<String> = found.into_iter().map(|r| r.app).collect();
        Ok(apps.into_iter().map(AppId).collect())
    }

    fn problems(&mut self) -> Problems {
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
        Problems {
            block: read().unwrap_or(Some(UNREADABLE)).map(str::to_owned),
            cap: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};

    fn block(app: &AppId) -> LimitRule {
        LimitRule {
            app: app.clone(),
            up_bps: None,
            down_bps: None,
            blocked: true,
        }
    }

    /// A group of this test's own, so real rules are never touched.
    fn limiter(label: &str) -> WindowsLimiter {
        WindowsLimiter::with_group(&format!("SluiceTest-{label}-{}", std::process::id()))
    }

    fn app() -> AppId {
        AppId(r"c:\sluice-test\no such program.exe".into())
    }

    fn blocked(limiter: &mut WindowsLimiter) -> Vec<AppId> {
        let applied = limiter.applied().unwrap();
        applied.into_iter().map(|a| a.app).collect()
    }

    fn elevated_or_skip() -> bool {
        let yes = sluice_ipc::transport::is_elevated().unwrap();
        if !yes {
            assert!(
                std::env::var_os("SLUICE_TEST_SERVICE").is_none_or(|v| v != "1"),
                "SLUICE_TEST_SERVICE=1 but this process is not elevated"
            );
            eprintln!("skipped: needs an elevated terminal");
        }
        yes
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
        let mut limiter = limiter("half");
        let app = app();
        limiter.apply(&block(&app)).unwrap();
        limiter
            .delete(|r| r.direction == NET_FW_RULE_DIR_IN)
            .unwrap();
        assert!(blocked(&mut limiter).is_empty());
        assert_eq!(limiter.owned().unwrap(), vec![app.clone()]);
        limiter.remove(&app).unwrap();
        assert!(limiter.owned().unwrap().is_empty());
    }

    #[test]
    fn one_group_never_removes_the_rules_of_another() {
        if !elevated_or_skip() {
            return;
        }
        let mut real = limiter("real");
        let mut other = limiter("other");
        let app = app();
        real.apply(&block(&app)).unwrap();
        other.apply(&block(&app)).unwrap();
        other.remove(&app).unwrap();
        assert_eq!(blocked(&mut real), vec![app]);
        assert_eq!(real.remove_all().unwrap(), 2);
    }

    #[test]
    fn caps_are_refused_for_now() {
        let mut rule = block(&app());
        rule.up_bps = Some(125_000);
        let err = limiter("caps").apply(&rule).unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    }

    #[test]
    fn reading_the_rules_needs_no_admin() {
        let mut limiter = limiter("read");
        assert_eq!(blocked(&mut limiter), Vec::new());
        limiter.remove(&app()).unwrap(); // removing a missing rule is fine
        let _ = limiter.problems();
    }

    #[test]
    fn a_block_appears_is_listed_and_goes_away() {
        if !elevated_or_skip() {
            return;
        }
        let mut limiter = limiter("block");
        let app = app();
        limiter.apply(&block(&app)).unwrap();
        limiter.apply(&block(&app)).unwrap(); // no duplicates
        assert_eq!(blocked(&mut limiter), vec![app.clone()]);
        assert_eq!(limiter.remove_all().unwrap(), 2);
        assert!(blocked(&mut limiter).is_empty());

        limiter.apply(&block(&app)).unwrap();
        let mut unblock = block(&app);
        unblock.blocked = false;
        limiter.apply(&unblock).unwrap(); // no block and no cap removes
        assert_eq!(limiter.remove_all().unwrap(), 0);
    }
}
