//! Saved sets of limits, and switching to one when its network is joined.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sluice_core::{profile_name_ok, MAX_PROFILES};
use sluice_ipc::ProfileInfo;
use sluice_store::{StoredLimit, StoredProfile};

use super::{key_of, lift, lock, stored, Change, Limits, MAX_RULES, TOO_MANY, UNSAVED};
use crate::history::unix_secs;

const UNREADABLE: &str = "Could not read the profiles.";
const BAD_NAME: &str = "A profile name has 1 to 40 characters, without quotes or backslashes.";
const NO_PROFILE: &str = "There is no profile of that name.";
const FULL: &str = "There are already 20 profiles. Delete one first.";
const NO_NETWORK: &str = "This PC is not on a network.";
const PARTLY: &str =
    "The profile is applied, but Windows did not take every limit. Sluice keeps trying.";

/// A joined network's id and name.
pub type Network = (String, String);

impl Limits {
    fn profiles_stored(&self) -> Result<Vec<StoredProfile>, String> {
        self.history
            .with_store(|s| s.profiles())
            .map_err(|_| UNREADABLE.to_owned())
    }

    fn profile(&self, name: &str) -> Result<StoredProfile, String> {
        self.profiles_stored()?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| NO_PROFILE.to_owned())
    }

    /// Programs blocked for being new, by version key. Those blocks are
    /// Sluice's, not part of the user's set.
    fn made_for_new(&self) -> Result<HashSet<String>, String> {
        let made = self
            .history
            .with_store(|s| s.blocked_new())
            .map_err(|_| UNREADABLE.to_owned())?;
        Ok(made.iter().map(|path| key_of(path)).collect())
    }

    /// Keep the limits of now as `name`.
    pub fn save_profile(&self, name: &str) -> Result<(), String> {
        if !profile_name_ok(name) {
            return Err(BAD_NAME.to_owned());
        }
        let profiles = self.profiles_stored()?;
        let known = profiles.iter().any(|p| p.name.eq_ignore_ascii_case(name));
        if !known && profiles.len() >= MAX_PROFILES {
            return Err(FULL.to_owned());
        }
        let made = self.made_for_new()?;
        let rules: Vec<StoredLimit> = stored(&self.history)?
            .into_iter()
            .filter(|r| !made.contains(&key_of(&r.app)))
            .collect();
        self.history
            .with_store(|s| s.save_profile(name, &rules))
            .map_err(|e| {
                tracing::warn!(error = %e, "could not save a profile");
                UNSAVED.to_owned()
            })
    }

    pub fn delete_profile(&self, name: &str) -> Result<(), String> {
        self.history
            .with_store(|s| s.delete_profile(name))
            .map_err(|_| UNSAVED.to_owned())
    }

    /// Switch to `name` whenever the network of now is joined, or no longer.
    pub fn bind_profile(&self, name: &str, here: bool) -> Result<(), String> {
        let network = if here {
            let now = lock(&self.network).clone();
            Some(now.ok_or_else(|| NO_NETWORK.to_owned())?)
        } else {
            None
        };
        let pair = network.as_ref().map(|(id, n)| (id.as_str(), n.as_str()));
        let found = self
            .history
            .with_store(|s| s.set_profile_network(name, pair))
            .map_err(|_| UNSAVED.to_owned())?;
        if !found {
            return Err(NO_PROFILE.to_owned());
        }
        // The limits of now stay until the network is joined again.
        if let Some((id, _)) = network {
            let _ = self
                .history
                .with_store(|s| s.set_profile_network_used(Some(&id)));
        }
        Ok(())
    }

    /// Make the limits those of `name`.
    pub fn apply_profile(&self, name: &str) -> Result<(), String> {
        if self.switch_to(&self.profile(name)?)? {
            Ok(())
        } else {
            Err(PARTLY.to_owned())
        }
    }

    /// The list first, in one piece, then the OS. `Ok(false)` when the list
    /// changed and the OS did not take all of it yet.
    fn switch_to(&self, profile: &StoredProfile) -> Result<bool, String> {
        // So that no new program is blocked half way through.
        let held = lock(&self.holding);
        let mut inner = lock(&self.inner);
        let rules = stored(&self.history)?;
        let made = self.made_for_new()?;
        let mut wanted: HashMap<String, &StoredLimit> = HashMap::new();
        for rule in &profile.rules {
            wanted.entry(key_of(&rule.app)).or_insert(rule);
        }
        let (mut put, mut lifted) = (Vec::new(), Vec::new());
        let mut kept = 0;
        for rule in &rules {
            let key = key_of(&rule.app);
            match wanted.get(&key) {
                Some(&want) => put.push(StoredLimit {
                    app: rule.app.clone(),
                    name: rule.name.clone(),
                    ..want.clone()
                }),
                // A new program stays blocked until the user says otherwise.
                None if made.contains(&key) => kept += 1,
                None => lifted.push(rule.clone()),
            }
        }
        let listed: HashSet<String> = rules.iter().map(|r| key_of(&r.app)).collect();
        put.extend(
            profile
                .rules
                .iter()
                .filter(|r| !listed.contains(&key_of(&r.app)))
                .cloned(),
        );
        if put.len() + kept > MAX_RULES {
            return Err(TOO_MANY.to_owned());
        }
        let gone: Vec<String> = lifted.iter().map(|r| r.app.clone()).collect();
        self.history
            .with_store(|s| s.replace_limits(&put, &gone))
            .map_err(|e| {
                tracing::warn!(error = %e, "could not switch the limits");
                UNSAVED.to_owned()
            })?;
        // The user's choice for each of these, not to be undone as new.
        for path in put.iter().map(|r| &r.app).chain(&gone) {
            let noted = self.history.with_store(|s| {
                s.mark_known(path, unix_secs())?;
                s.forget_new(path)
            });
            if let Err(e) = noted {
                tracing::warn!(error = %e, "could not note the choice");
            }
        }
        inner.seen = None;
        let mut all = true;
        for row in &lifted {
            if let Err(e) = lift(inner.limiter.as_mut(), row) {
                tracing::warn!(error = %e, "could not lift a limit");
                inner.repair.push((Change::Block(false), row.app.clone()));
                all = false;
            }
        }
        drop(inner);
        drop(held);
        self.refresh_follow();
        if put.iter().any(|r| r.quota.is_some()) {
            self.read_usage(&mut lock(&self.usage), (self.clock)(), Duration::ZERO);
        }
        if !self.reconcile() {
            let mut schedules = lock(&self.schedules);
            schedules.behind = true;
            schedules.retry_at = None;
            all = false;
        }
        Ok(all)
    }

    /// Note the networks joined now, and switch to the profile of one that was
    /// not joined before. Staying on a network, or dropping off it for a
    /// moment, changes nothing, so what the user changes there is kept.
    pub fn follow_network(&self, joined: &[Network]) {
        *lock(&self.network) = joined.first().cloned();
        if joined.is_empty() {
            return;
        }
        let read = self
            .history
            .with_store(|s| Ok::<_, sluice_store::Error>((s.profiles()?, s.profile_network()?)));
        let Ok((profiles, used)) = read else {
            return;
        };
        let on = |id: &str| joined.iter().any(|(joined, _)| joined == id);
        let bound = |id: &str| {
            profiles
                .iter()
                .find(|p| p.network.as_ref().is_some_and(|(n, _)| n == id))
        };
        if used
            .as_deref()
            .is_some_and(|id| on(id) && bound(id).is_some())
        {
            return;
        }
        let next = joined.iter().find_map(|(id, _)| Some((id, bound(id)?)));
        let now_used = match next {
            Some((id, profile)) => match self.switch_to(profile) {
                Ok(_) => Some(id.as_str()),
                Err(e) => {
                    tracing::warn!(error = e, "could not switch to a network's profile");
                    return;
                }
            },
            None => None,
        };
        if now_used != used.as_deref() {
            if let Err(e) = self
                .history
                .with_store(|s| s.set_profile_network_used(now_used))
            {
                tracing::warn!(error = %e, "could not note the network");
            }
        }
    }

    /// What the reply says of profiles: each of them, and the network's name.
    pub(super) fn profile_info(&self) -> (Vec<ProfileInfo>, Option<String>) {
        let profiles = self
            .profiles_stored()
            .unwrap_or_default()
            .into_iter()
            .map(|p| ProfileInfo {
                apps: p.rules.len() as u32,
                network: p.network.map(|(_, name)| name),
                name: p.name,
            })
            .collect();
        let network = lock(&self.network).clone().map(|(_, name)| name);
        (profiles, network)
    }
}

#[cfg(test)]
mod tests {
    use sluice_core::AppId;

    use super::*;
    use crate::history::History;
    use crate::testutil::Fake;

    const A: &str = r"c:\games\a.exe";
    const B: &str = r"c:\games\b.exe";

    fn id(path: &str) -> AppId {
        AppId(path.to_owned())
    }

    fn setup() -> (Limits, Fake) {
        let fake = Fake::default();
        let limits = Limits::new(History::in_memory(), Box::new(fake.clone()), true);
        (limits, fake)
    }

    /// Each listed path, blocked or not.
    fn rows(limits: &Limits) -> Vec<(String, bool)> {
        let rules = limits.reply().unwrap().rules;
        rules.into_iter().map(|r| (r.app, r.blocked)).collect()
    }

    fn blocked(fake: &Fake, path: &str) -> bool {
        fake.state()
            .applied
            .get(&id(path))
            .is_some_and(|a| a.blocked)
    }

    fn net(id: &str) -> Network {
        (id.to_owned(), format!("name of {id}"))
    }

    #[test]
    fn a_profile_brings_back_exactly_its_limits() {
        let (limits, fake) = setup();
        limits.set_blocked(&id(A), true).unwrap();
        limits.save_profile("Work").unwrap();
        limits.set_blocked(&id(A), false).unwrap();
        limits.set_cap(&id(B), Some(100_000)).unwrap();
        limits.save_profile("Home").unwrap();

        limits.apply_profile("work").unwrap();
        assert_eq!(rows(&limits), [(A.to_owned(), true)]);
        assert!(blocked(&fake, A));
        assert!(!fake.state().applied.contains_key(&id(B)));
        limits.apply_profile("Home").unwrap();
        assert_eq!(rows(&limits), [(B.to_owned(), false)]);
        assert!(!blocked(&fake, A));
        assert_eq!(limits.apply_profile("Cafe"), Err(NO_PROFILE.to_owned()));
        let (profiles, _) = limits.profile_info();
        assert_eq!(profiles.len(), 2);
    }

    #[test]
    fn a_block_made_for_being_new_is_not_part_of_a_set() {
        let (limits, fake) = setup();
        limits.save_profile("Empty").unwrap();
        limits.set_blocked(&id(A), true).unwrap();
        limits
            .history
            .with_store(|s| s.mark_blocked_new(A))
            .unwrap();
        limits.save_profile("Later").unwrap();
        limits.apply_profile("Empty").unwrap();
        assert!(blocked(&fake, A), "it stays blocked");
        assert_eq!(limits.profile("Later").unwrap().rules, []);
    }

    #[test]
    fn a_network_switches_once_when_it_is_joined() {
        let (limits, fake) = setup();
        limits.set_blocked(&id(A), true).unwrap();
        limits.save_profile("Phone").unwrap();
        limits.set_blocked(&id(A), false).unwrap();
        assert_eq!(
            limits.bind_profile("Phone", true),
            Err(NO_NETWORK.to_owned())
        );
        limits.follow_network(&[net("phone")]);
        limits.bind_profile("Phone", true).unwrap();
        limits.follow_network(&[net("phone")]);
        assert!(!blocked(&fake, A), "binding changes nothing by itself");

        limits.follow_network(&[net("home")]);
        limits.follow_network(&[net("phone")]);
        assert!(blocked(&fake, A));
        // Unblocked by hand, it stays so through a drop.
        limits.set_blocked(&id(A), false).unwrap();
        limits.follow_network(&[]);
        limits.follow_network(&[net("phone")]);
        assert!(!blocked(&fake, A));

        limits.bind_profile("Phone", false).unwrap();
        limits.follow_network(&[net("home")]);
        limits.follow_network(&[net("phone")]);
        assert!(!blocked(&fake, A));
    }

    #[test]
    fn a_name_has_to_be_fit_for_a_command_line() {
        let (limits, _) = setup();
        for name in ["", " a", "a\"b", r"a\b", "a\n"] {
            assert_eq!(
                limits.save_profile(name),
                Err(BAD_NAME.to_owned()),
                "{name:?}"
            );
        }
    }
}
