//! Per-app limits: the list the user chose, kept in the history database and
//! mirrored into the OS by a [`Limiter`]. The service is the only writer.
//!
//! Every method but [`Limits::claim_follow`] reads the database and the OS,
//! so call them from a blocking thread.

// Only Windows has a limiter so far.
#![cfg_attr(not(windows), allow(dead_code))]

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use sluice_core::{limitable, version_key, AppId, Applied, LimitRule, Limiter, Problems};
use sluice_ipc::{LimitStatus, LimitsReply};
use sluice_store::StoredLimit;

use crate::history::History;

/// Most apps with a limit.
const MAX_RULES: usize = 200;

/// How long what the OS holds is trusted before it is read again. A change
/// made here reads it again at once.
const REREAD_AFTER: Duration = Duration::from_secs(10);

const REFUSED: &str = "This app cannot be limited.";
const NO_CAPS: &str = "Upload caps are not supported yet.";
pub const NEEDS_ADMIN: &str = "Changing limits needs administrator approval.";
const FIREWALL: &str = "Could not change the firewall.";
const UNSAVED: &str = "Could not save the limit.";
const TOO_MANY: &str = "Too many apps are limited.";
pub const UNAVAILABLE: &str = "limits unavailable";

/// The firewall rule group of a service. One with its own data folder (a
/// developer's or a test's) has its own, so it never touches the real rules.
pub fn firewall_group(default_data: bool) -> &'static str {
    if default_data {
        "Sluice"
    } else {
        "Sluice (dev)"
    }
}

/// The group whose rules `uninstall` removes. A second service name on the
/// real data folder shares the real rules, so it removes none.
pub fn group_to_clear(real_name: bool, default_data: bool) -> Option<&'static str> {
    (real_name || !default_data).then(|| firewall_group(default_data))
}

/// Whether a caller may change limits.
pub fn may_change(prompt: bool, is_admin: bool) -> bool {
    is_admin || !prompt
}

/// What the OS holds, as last read.
struct Seen {
    at: Instant,
    applied: Vec<Applied>,
    problems: Problems,
}

struct Inner {
    limiter: Box<dyn Limiter>,
    seen: Option<Seen>,
}

/// What the tick asks about every running app, apart from [`Inner`] so it
/// never waits for the OS.
#[derive(Default)]
struct Follow {
    /// Version keys of the limited apps.
    keys: HashSet<String>,
    /// Paths that have a rule or are getting one.
    known: HashSet<AppId>,
}

#[derive(Clone)]
pub struct Limits {
    history: History,
    inner: Arc<Mutex<Inner>>,
    follow: Arc<Mutex<Follow>>,
    /// Whether rules the list does not know are ours to remove. False for a
    /// service with its own data folder, which shares the OS with the real one.
    owns_rules: bool,
}

/// The stored list, or why there is none. An unreadable list is not an empty
/// one: nothing may be changed on the strength of it.
fn stored(history: &History) -> Result<Vec<StoredLimit>, String> {
    history.with_store(|s| s.limits()).map_err(|e| {
        tracing::warn!(error = %e, "could not read the limits");
        UNAVAILABLE.to_owned()
    })
}

fn key_of(path: &str) -> String {
    version_key(&AppId(path.to_owned()))
}

/// A name for an app history has not seen: the file name without extension.
fn stem(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    file.rsplit_once('.')
        .map_or(file, |(name, _)| name)
        .to_owned()
}

fn blocking_rule(limit: &StoredLimit) -> LimitRule {
    LimitRule {
        app: AppId(limit.app.clone()),
        up_bps: limit.up_bps,
        down_bps: None,
        blocked: limit.blocked,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Limits {
    pub fn new(history: History, limiter: Box<dyn Limiter>, owns_rules: bool) -> Self {
        let limits = Self {
            history,
            inner: Arc::new(Mutex::new(Inner {
                limiter,
                seen: None,
            })),
            follow: Arc::default(),
            owns_rules,
        };
        limits.refresh_follow();
        limits
    }

    /// Make the OS match the list: add missing rules, and remove leftovers of
    /// ours. Does nothing when either side cannot be read.
    pub fn reconcile(&self) {
        let mut inner = lock(&self.inner);
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        // Whole blocks, and everything of ours, half blocks included.
        let read = inner
            .limiter
            .applied()
            .and_then(|applied| Ok((applied, inner.limiter.owned()?)));
        let (applied, owned) = match read {
            Ok(read) => read,
            Err(e) => {
                tracing::warn!(error = %e, "could not read the firewall rules");
                return;
            }
        };
        for rule in rules.iter().filter(|r| r.blocked) {
            if !applied.iter().any(|a| a.app.0 == rule.app && a.blocked) {
                if let Err(e) = inner.limiter.apply(&blocking_rule(rule)) {
                    tracing::warn!(error = %e, "could not restore a limit");
                }
            }
        }
        if self.owns_rules {
            for app in owned {
                if !rules.iter().any(|r| r.app == app.0) {
                    if let Err(e) = inner.limiter.remove(&app) {
                        tracing::warn!(error = %e, "could not remove a leftover rule");
                    }
                }
            }
        }
        inner.seen = None;
    }

    /// Add or change a limit: the OS first, then the list.
    pub fn set(&self, rule: LimitRule) -> Result<(), String> {
        if !rule.blocked && rule.up_bps.is_none() && rule.down_bps.is_none() {
            return self.remove(&rule.app);
        }
        if !limitable(&rule.app) {
            return Err(REFUSED.to_owned());
        }
        if rule.up_bps.is_some() || rule.down_bps.is_some() {
            return Err(NO_CAPS.to_owned());
        }
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        let existing = rules.iter().any(|r| r.app == rule.app.0);
        if !existing && rules.len() >= MAX_RULES {
            return Err(TOO_MANY.to_owned());
        }
        let name = self
            .history
            .with_store(|s| s.app_name(&rule.app.0))
            .ok()
            .flatten()
            .unwrap_or_else(|| stem(&rule.app.0));
        inner.seen = None;
        if let Err(e) = inner.limiter.apply(&rule) {
            tracing::warn!(error = %e, "could not apply a limit");
            return Err(FIREWALL.to_owned());
        }
        let limit = StoredLimit {
            app: rule.app.0.clone(),
            name,
            blocked: rule.blocked,
            up_bps: rule.up_bps,
        };
        if let Err(e) = self.history.with_store(|s| s.put_limit(&limit)) {
            tracing::warn!(error = %e, "could not save a limit");
            if !existing {
                let _ = inner.limiter.remove(&rule.app);
            }
            return Err(UNSAVED.to_owned());
        }
        drop(inner);
        self.refresh_follow();
        Ok(())
    }

    /// Lift the limit on `app` and on every other version of it.
    pub fn remove(&self, app: &AppId) -> Result<(), String> {
        let mut inner = lock(&self.inner);
        let key = version_key(app);
        let mut targets: Vec<String> = stored(&self.history)?
            .into_iter()
            .map(|r| r.app)
            .filter(|path| key_of(path) == key && *path != app.0)
            .collect();
        targets.push(app.0.clone());
        inner.seen = None;
        for path in targets {
            if let Err(e) = inner.limiter.remove(&AppId(path.clone())) {
                tracing::warn!(error = %e, "could not remove a limit");
                return Err(FIREWALL.to_owned());
            }
            if let Err(e) = self.history.with_store(|s| s.delete_limit(&path)) {
                tracing::warn!(error = %e, "could not delete a limit");
                return Err(UNSAVED.to_owned());
            }
        }
        drop(inner);
        self.refresh_follow();
        Ok(())
    }

    /// Whether changes need admin approval. Yes when it cannot be read.
    pub fn prompt(&self) -> bool {
        self.history
            .with_store(|s| s.limit_prompt())
            .unwrap_or(true)
    }

    pub fn set_prompt(&self, on: bool) -> Result<(), String> {
        self.history
            .with_store(|s| s.set_limit_prompt(on))
            .map_err(|e| {
                tracing::warn!(error = %e, "could not save the prompt setting");
                UNSAVED.to_owned()
            })
    }

    /// Every limit, and whether each is in effect.
    pub fn reply(&self) -> Result<LimitsReply, String> {
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        if inner
            .seen
            .as_ref()
            .is_none_or(|s| s.at.elapsed() >= REREAD_AFTER)
        {
            let applied = inner.limiter.applied().unwrap_or_else(|e| {
                tracing::warn!(error = %e, "could not read the firewall rules");
                Vec::new()
            });
            let problems = inner.limiter.problems();
            inner.seen = Some(Seen {
                at: Instant::now(),
                applied,
                problems,
            });
        }
        let seen = inner.seen.as_ref().expect("read above");
        let problem = seen.problems.block.clone();
        let rules = rules
            .into_iter()
            .map(|r| LimitStatus {
                active: r.blocked
                    && problem.is_none()
                    && seen.applied.iter().any(|a| a.app.0 == r.app && a.blocked),
                app: r.app,
                name: r.name,
                blocked: r.blocked,
                up_bps: r.up_bps,
            })
            .collect();
        Ok(LimitsReply {
            rules,
            prompt: self.prompt(),
            problem,
        })
    }

    /// Whether `app` is a new path of a limited app, answering yes only once.
    /// Reads nothing, so the tick may ask.
    pub fn claim_follow(&self, app: &AppId) -> bool {
        let mut follow = lock(&self.follow);
        if follow.keys.is_empty() || follow.known.contains(app) {
            return false;
        }
        if !follow.keys.contains(&version_key(app)) || !limitable(app) {
            return false;
        }
        follow.known.insert(app.clone());
        true
    }

    /// Give a new version of a limited app the same limit, and drop the rules
    /// of versions whose file is gone (`exists` says which are).
    pub fn follow(&self, app: &AppId, name: &str, exists: impl Fn(&AppId) -> bool) {
        if !limitable(app) {
            return;
        }
        let mut inner = lock(&self.inner);
        // Read under the lock: the limit may have been lifted meanwhile.
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        let key = version_key(app);
        let same: Vec<&StoredLimit> = rules.iter().filter(|r| key_of(&r.app) == key).collect();
        let Some(source) = same.first() else {
            return;
        };
        if same.iter().any(|r| r.app == app.0) {
            return;
        }
        let limit = StoredLimit {
            app: app.0.clone(),
            name: name.to_owned(),
            ..(*source).clone()
        };
        inner.seen = None;
        if let Err(e) = inner.limiter.apply(&blocking_rule(&limit)) {
            tracing::warn!(error = %e, "could not limit a new version");
            return;
        }
        if let Err(e) = self.history.with_store(|s| s.put_limit(&limit)) {
            tracing::warn!(error = %e, "could not save a new version's limit");
            let _ = inner.limiter.remove(app);
            return;
        }
        for old in same {
            let path = AppId(old.app.clone());
            if !exists(&path) && inner.limiter.remove(&path).is_ok() {
                if let Err(e) = self.history.with_store(|s| s.delete_limit(&old.app)) {
                    tracing::warn!(error = %e, "could not delete an old version's limit");
                }
            }
        }
        drop(inner);
        self.refresh_follow();
    }

    /// Bring [`Follow`] in line with the list. A claim that failed is offered
    /// again after the next change.
    fn refresh_follow(&self) {
        let Ok(rules) = stored(&self.history) else {
            return;
        };
        let mut follow = lock(&self.follow);
        follow.keys = rules.iter().map(|r| key_of(&r.app)).collect();
        follow.known = rules.into_iter().map(|r| AppId(r.app)).collect();
    }
}

#[cfg(test)]
mod tests {
    use sluice_core::{AppId, LimitRule};
    use sluice_store::{Store, StoredLimit};

    use super::*;
    use crate::history::History;
    use crate::testutil::{Fake, TempDir};

    const APP: &str = r"c:\games\a.exe";
    const OTHER: &str = r"c:\games\b.exe";
    const OLD: &str = r"c:\u\app-1.0.9\a.exe";
    const NEW: &str = r"c:\u\app-1.0.10\a.exe";

    fn id(path: &str) -> AppId {
        AppId(path.to_owned())
    }

    fn block(path: &str) -> LimitRule {
        LimitRule {
            app: id(path),
            up_bps: None,
            down_bps: None,
            blocked: true,
        }
    }

    fn stored(path: &str) -> StoredLimit {
        StoredLimit {
            app: path.to_owned(),
            name: "A".to_owned(),
            blocked: true,
            up_bps: None,
        }
    }

    fn setup(owns_rules: bool) -> (Limits, Fake, History) {
        let history = History::in_memory();
        let fake = Fake::default();
        let limits = Limits::new(history.clone(), Box::new(fake.clone()), owns_rules);
        (limits, fake, history)
    }

    fn listed(limits: &Limits) -> Vec<(String, bool)> {
        limits
            .reply()
            .unwrap()
            .rules
            .into_iter()
            .map(|r| (r.app, r.active))
            .collect()
    }

    #[test]
    fn only_admins_may_change_while_the_prompt_is_on() {
        assert!(!may_change(true, false));
        assert!(may_change(true, true));
        assert!(may_change(false, false));
        assert!(may_change(false, true));
    }

    #[test]
    fn the_prompt_is_on_and_can_be_switched_off() {
        let (limits, _, _) = setup(true);
        assert!(limits.prompt());
        assert!(limits.reply().unwrap().prompt);
        limits.set_prompt(false).unwrap();
        assert!(!limits.prompt());
        assert!(!limits.reply().unwrap().prompt);
    }

    #[test]
    fn a_block_is_applied_then_stored() {
        let (limits, fake, _) = setup(true);
        limits.set(block(APP)).unwrap();
        assert_eq!(fake.applied_paths(), [APP]);
        let rules = limits.reply().unwrap().rules;
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "a"); // the file stem: history knows no name
        assert!(rules[0].blocked && rules[0].active);
    }

    #[test]
    fn a_rule_with_nothing_to_limit_removes() {
        let (limits, fake, _) = setup(true);
        limits.set(block(APP)).unwrap();
        let mut off = block(APP);
        off.blocked = false;
        limits.set(off).unwrap();
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn a_failed_firewall_change_stores_nothing() {
        let (limits, fake, _) = setup(true);
        fake.state().fail = true;
        assert_eq!(
            limits.set(block(APP)).unwrap_err(),
            "Could not change the firewall."
        );
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn refused_apps_and_caps_change_nothing() {
        let (limits, fake, _) = setup(true);
        assert_eq!(
            limits
                .set(block(r"c:\windows\system32\svchost.exe"))
                .unwrap_err(),
            "This app cannot be limited."
        );
        let mut cap = block(APP);
        cap.up_bps = Some(1);
        assert_eq!(
            limits.set(cap).unwrap_err(),
            "Upload caps are not supported yet."
        );
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
    }

    #[test]
    fn the_number_of_rules_is_bounded() {
        let (limits, _, history) = setup(true);
        history.with_store(|s| {
            for i in 0..200 {
                s.put_limit(&stored(&format!(r"c:\many\{i}.exe"))).unwrap();
            }
        });
        assert_eq!(
            limits.set(block(APP)).unwrap_err(),
            "Too many apps are limited."
        );
        // An app that already has a rule can still be changed.
        limits.set(block(r"c:\many\0.exe")).unwrap();
    }

    #[test]
    fn reconcile_adds_missing_rules_and_removes_leftovers() {
        let (limits, fake, history) = setup(true);
        history.with_store(|s| s.put_limit(&stored(APP)).unwrap());
        fake.hold(OTHER, true, None);
        limits.reconcile();
        assert_eq!(fake.applied_paths(), [APP]);
    }

    #[test]
    fn a_leftover_half_block_is_removed() {
        let (limits, fake, _) = setup(true);
        fake.state().partial.insert(id(OTHER));
        limits.reconcile();
        assert!(fake.state().partial.is_empty());
    }

    #[test]
    fn a_developer_service_has_firewall_rules_of_its_own() {
        assert_eq!(firewall_group(true), "Sluice");
        assert_ne!(firewall_group(false), firewall_group(true));
        // Uninstalling clears the rules that service made, and no others.
        assert_eq!(group_to_clear(true, true), Some("Sluice"));
        assert_eq!(group_to_clear(false, true), None);
        for real_name in [true, false] {
            assert_eq!(
                group_to_clear(real_name, false),
                Some(firewall_group(false))
            );
        }
    }

    #[test]
    fn a_second_service_removes_nothing() {
        let (limits, fake, _) = setup(false);
        fake.hold(OTHER, true, None);
        limits.reconcile();
        assert_eq!(fake.applied_paths(), [OTHER]);
    }

    #[test]
    fn an_unreadable_list_changes_no_rules() {
        let dir = TempDir::new("limits-broken");
        let path = dir.path().join("history.db");
        let history = History::from_store(Store::open(&path).unwrap());
        let fake = Fake::default();
        fake.hold(OTHER, true, None);
        let limits = Limits::new(history, Box::new(fake.clone()), true);
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("DROP TABLE limits")
            .unwrap();

        limits.reconcile();
        assert_eq!(fake.applied_paths(), [OTHER]);
        assert_eq!(limits.reply().unwrap_err(), "limits unavailable");
        assert_eq!(limits.set(block(APP)).unwrap_err(), "limits unavailable");
        assert_eq!(limits.remove(&id(APP)).unwrap_err(), "limits unavailable");
        assert_eq!(fake.applied_paths(), [OTHER]);
    }

    #[test]
    fn a_new_version_keeps_the_block() {
        let (limits, fake, _) = setup(true);
        limits.set(block(OLD)).unwrap();
        assert!(!limits.claim_follow(&id(OLD)));
        assert!(!limits.claim_follow(&id(OTHER)));
        assert!(limits.claim_follow(&id(NEW)));
        assert!(!limits.claim_follow(&id(NEW)));
        limits.follow(&id(NEW), "A", |a| !a.0.contains("1.0.9"));
        assert_eq!(fake.applied_paths(), [NEW]);
        assert_eq!(listed(&limits), [(NEW.to_owned(), true)]);
    }

    #[test]
    fn a_version_still_installed_keeps_its_own_block() {
        let (limits, fake, _) = setup(true);
        limits.set(block(OLD)).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        assert_eq!(fake.applied_paths(), [NEW, OLD]);
    }

    #[test]
    fn unblocking_removes_every_version() {
        let (limits, fake, _) = setup(true);
        limits.set(block(OLD)).unwrap();
        limits.follow(&id(NEW), "A", |_| true);
        limits.remove(&id(NEW)).unwrap();
        assert!(fake.applied_paths().is_empty());
        assert!(listed(&limits).is_empty());
        assert!(!limits.claim_follow(&id(OLD)));
        // A follow that was already on its way adds nothing back.
        limits.follow(&id(NEW), "A", |_| true);
        assert!(fake.applied_paths().is_empty());
    }

    #[test]
    fn a_firewall_that_is_off_shows_nothing_active() {
        let (limits, fake, _) = setup(true);
        fake.state().problems.block = Some("off".into());
        limits.set(block(APP)).unwrap();
        assert_eq!(listed(&limits), [(APP.to_owned(), false)]);
        assert_eq!(limits.reply().unwrap().problem.as_deref(), Some("off"));
    }

    #[test]
    fn an_unapplied_rule_is_not_active() {
        let (limits, _, history) = setup(true);
        history.with_store(|s| s.put_limit(&stored(APP)).unwrap());
        assert_eq!(listed(&limits), [(APP.to_owned(), false)]);
    }

    #[test]
    fn the_firewall_is_not_read_again_until_something_changes() {
        let (limits, fake, _) = setup(true);
        limits.set(block(APP)).unwrap();
        assert_eq!(listed(&limits), [(APP.to_owned(), true)]);
        fake.state().applied.clear();
        assert_eq!(listed(&limits), [(APP.to_owned(), true)]); // cached
        limits.set(block(OTHER)).unwrap();
        assert_eq!(
            listed(&limits),
            [(APP.to_owned(), false), (OTHER.to_owned(), true)]
        );
    }
}
