//! Saved sets of limits, and switching to one when its network is joined.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use sluice_core::{profile_name_ok, MAX_PROFILES};
use sluice_ipc::ProfileInfo;
use sluice_store::{StoredLimit, StoredProfile};

use super::{key_of, lock, stored, Change, Limits, MAX_RULES, TOO_MANY, UNSAVED};
use crate::history::unix_secs;

const UNREADABLE: &str = "Could not read the profiles.";
const BAD_NAME: &str = "A profile name has 1 to 40 characters, without quotes or backslashes.";
const NO_PROFILE: &str = "There is no profile of that name.";
const FULL: &str = "There are already 20 profiles. Delete one first.";
const NO_NETWORK: &str = "This PC is not on a network.";
/// A network has to be missing from this many reads in a row to count as
/// left. They are ten seconds apart, and none are made while the PC sleeps.
const GONE_AFTER: u32 = 6;

/// A joined network's id and name.
pub type Network = (String, String);

#[derive(Default)]
pub(super) struct Watch {
    /// The first of the networks joined now.
    current: Option<Network>,
    /// The networks joined lately, each with how many reads it has been
    /// missing from. `None` before the first read.
    seen: Option<HashMap<String, u32>>,
}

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
        // A new program half way through being blocked would look like the
        // user's own.
        let _held = lock(&self.holding);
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

    /// Note which networks are joined now.
    pub fn note_networks(&self, joined: &[Network]) {
        lock(&self.network).current = joined.first().cloned();
    }

    /// Whether the network of now is one of the user's own. `None` without a
    /// network, and on Windows, which marks them itself.
    pub(super) fn own_network(&self) -> Option<bool> {
        let (id, _) = lock(&self.network).current.clone()?;
        if cfg!(windows) {
            return None;
        }
        let own = self.history.with_store(|s| s.own_networks()).ok()?;
        Some(own.contains(&id))
    }

    /// Mark the network of now as one of the user's own, or no longer.
    pub fn set_own_network(&self, own: bool) -> Result<(), String> {
        let now = lock(&self.network).current.clone();
        let (id, _) = now.ok_or_else(|| NO_NETWORK.to_owned())?;
        self.history
            .with_store(|s| s.set_own_network(&id, own))
            .map_err(|_| UNSAVED.to_owned())
    }

    /// Switch to `name` whenever the network of now is joined, or no longer.
    pub fn bind_profile(&self, name: &str, here: bool) -> Result<(), String> {
        let network = if here {
            let now = lock(&self.network).current.clone();
            Some(now.ok_or_else(|| NO_NETWORK.to_owned())?)
        } else {
            None
        };
        // Joined already, so the limits of now stay until it is joined again.
        if let Some((id, _)) = &network {
            if let Some(seen) = lock(&self.network).seen.as_mut() {
                seen.insert(id.clone(), 0);
            }
        }
        let pair = network.as_ref().map(|(id, n)| (id.as_str(), n.as_str()));
        let found = self
            .history
            .with_store(|s| s.set_profile_network(name, pair))
            .map_err(|_| UNSAVED.to_owned())?;
        if found {
            Ok(())
        } else {
            Err(NO_PROFILE.to_owned())
        }
    }

    /// Make the limits those of `name`. What Windows did not take yet shows as
    /// not in effect and is tried again.
    pub fn apply_profile(&self, name: &str) -> Result<(), String> {
        self.switch_to(&self.profile(name)?)
    }

    /// The list first, in one piece, then the OS. An error means the list is
    /// as it was.
    fn switch_to(&self, profile: &StoredProfile) -> Result<(), String> {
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
        // Each kind on its own, so one that fails does not keep the other, and
        // is tried again.
        for row in &lifted {
            let off = StoredLimit {
                blocked: false,
                up_bps: None,
                ..row.clone()
            };
            let kinds = [
                row.blocked.then_some(Change::Block(false)),
                row.up_bps.map(|_| Change::Cap(None)),
            ];
            for change in kinds.into_iter().flatten() {
                if let Err(e) = change.apply(inner.limiter.as_mut(), &off) {
                    tracing::warn!(error = %e, "could not lift a limit");
                    inner.repair.push((change, row.app.clone()));
                }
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
        }
        Ok(())
    }

    /// Note the networks joined now, and switch to the profile of one that has
    /// just been joined. Dropping off a network for a moment, sleeping or
    /// restarting on it changes nothing, so what the user changes there is
    /// kept.
    pub fn follow_network(&self, joined: &[Network]) {
        self.note_networks(joined);
        if joined.is_empty() {
            return;
        }
        let read = self
            .history
            .with_store(|s| Ok::<_, sluice_store::Error>((s.profiles()?, s.profile_network()?)));
        let Ok((profiles, used)) = read else {
            return;
        };
        let (first, arrived, left) = {
            let mut watch = lock(&self.network);
            let first = watch.seen.is_none();
            let seen = watch.seen.get_or_insert_with(HashMap::new);
            let arrived: Vec<&Network> = joined
                .iter()
                .filter(|(id, _)| !seen.contains_key(id))
                .collect();
            let mut left = Vec::new();
            seen.retain(|id, missing| {
                *missing += 1;
                let kept = *missing < GONE_AFTER || joined.iter().any(|(on, _)| on == id);
                if !kept {
                    left.push(id.clone());
                }
                kept
            });
            seen.extend(joined.iter().map(|(id, _)| (id.clone(), 0)));
            (first, arrived, left)
        };
        let bound = |id: &str| {
            profiles
                .iter()
                .find(|p| p.network.as_ref().is_some_and(|(n, _)| n == id))
        };
        let used = used.as_deref();
        // Restarted where the last switch was made.
        if first && used.is_some_and(|u| joined.iter().any(|(id, _)| id == u) && bound(u).is_some())
        {
            return;
        }
        let left_used = used.is_some_and(|u| left.iter().any(|id| id == u));
        let next = arrived
            .iter()
            .find_map(|(id, _)| Some((id, bound(id)?)))
            .or_else(|| {
                // The one in use is gone, and another is still here.
                left_used
                    .then(|| joined.iter().find_map(|(id, _)| Some((id, bound(id)?))))
                    .flatten()
            });
        let now_used = match next {
            Some((id, profile)) => match self.switch_to(profile) {
                Ok(()) => Some(id.as_str()),
                Err(e) => {
                    tracing::warn!(error = e, "could not switch to a network's profile");
                    // Too many limits will not fix itself. Anything else may.
                    if e != TOO_MANY {
                        if let Some(seen) = lock(&self.network).seen.as_mut() {
                            seen.remove(id);
                        }
                    }
                    return;
                }
            },
            None if left_used => None,
            None => return,
        };
        if let Err(e) = self
            .history
            .with_store(|s| s.set_profile_network_used(now_used))
        {
            tracing::warn!(error = %e, "could not note the network");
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
        let network = lock(&self.network).current.clone().map(|(_, name)| name);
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
    fn the_network_of_now_is_marked_and_no_other() {
        let (limits, _) = setup();
        assert_eq!(limits.set_own_network(true), Err(NO_NETWORK.to_owned()));
        limits.note_networks(&[net("home")]);
        limits.set_own_network(true).unwrap();
        let own = || limits.history.with_store(|s| s.own_networks()).unwrap();
        assert_eq!(own(), ["home".to_owned()].into());
        // Windows says it itself.
        let told = |own| (!cfg!(windows)).then_some(own);
        assert_eq!(limits.own_network(), told(true));
        limits.note_networks(&[net("cafe")]);
        assert_eq!(limits.own_network(), told(false));
        limits.set_own_network(false).unwrap();
        assert_eq!(own(), ["home".to_owned()].into());
        limits.note_networks(&[]);
        assert_eq!(limits.own_network(), None);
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

    /// Read the same networks until the ones missing count as left.
    fn stay(limits: &Limits, networks: &[Network]) {
        for _ in 0..GONE_AFTER {
            limits.follow_network(networks);
        }
    }

    #[test]
    fn a_network_switches_once_when_it_is_joined() {
        let (limits, fake) = setup();
        let (phone, home, vpn) = (net("phone"), net("home"), net("vpn"));
        limits.set_blocked(&id(A), true).unwrap();
        limits.save_profile("Phone").unwrap();
        limits.set_blocked(&id(A), false).unwrap();
        assert_eq!(
            limits.bind_profile("Phone", true),
            Err(NO_NETWORK.to_owned())
        );
        limits.follow_network(std::slice::from_ref(&phone));
        limits.bind_profile("Phone", true).unwrap();
        stay(&limits, std::slice::from_ref(&phone));
        assert!(!blocked(&fake, A), "binding changes nothing by itself");

        stay(&limits, std::slice::from_ref(&home));
        limits.follow_network(std::slice::from_ref(&phone));
        assert!(blocked(&fake, A));
        // Unblocked by hand, it stays so through a drop, with or without
        // another network up.
        limits.set_blocked(&id(A), false).unwrap();
        limits.follow_network(&[]);
        limits.follow_network(&[phone.clone(), vpn.clone()]);
        limits.follow_network(std::slice::from_ref(&vpn));
        limits.follow_network(&[phone.clone(), vpn.clone()]);
        assert!(!blocked(&fake, A));

        limits.bind_profile("Phone", false).unwrap();
        stay(&limits, std::slice::from_ref(&home));
        limits.follow_network(std::slice::from_ref(&phone));
        assert!(!blocked(&fake, A));
    }

    #[test]
    fn going_back_within_a_minute_ends_on_the_right_profile() {
        let (limits, fake) = setup();
        let (phone, home) = (net("phone"), net("home"));
        limits.save_profile("Home").unwrap();
        limits.set_blocked(&id(A), true).unwrap();
        limits.save_profile("Phone").unwrap();
        limits.follow_network(std::slice::from_ref(&home));
        limits.bind_profile("Home", true).unwrap();
        limits.follow_network(std::slice::from_ref(&phone));
        limits.bind_profile("Phone", true).unwrap();

        stay(&limits, std::slice::from_ref(&home));
        limits.follow_network(std::slice::from_ref(&phone));
        limits.follow_network(std::slice::from_ref(&home));
        stay(&limits, std::slice::from_ref(&home));
        assert!(!blocked(&fake, A), "home's limits");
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
