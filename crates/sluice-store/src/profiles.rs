//! Saved sets of limits, and the network each one is for.

use rusqlite::{params, OptionalExtension};

use crate::{limit_row, write_limit, Result, Store, StoredLimit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredProfile {
    pub name: String,
    /// The network it is switched to on, and that network's name.
    pub network: Option<(String, String)>,
    pub rules: Vec<StoredLimit>,
}

impl Store {
    /// Every profile, by name.
    pub fn profiles(&self) -> Result<Vec<StoredProfile>> {
        let mut profiles: Vec<StoredProfile> = self
            .conn
            .prepare_cached("SELECT name, network, network_name FROM profiles ORDER BY name")?
            .query_map([], |r| {
                Ok(StoredProfile {
                    name: r.get(0)?,
                    network: r
                        .get::<_, Option<String>>(1)?
                        .map(|id| Ok::<_, rusqlite::Error>((id, r.get(2)?)))
                        .transpose()?,
                    rules: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut rules = self.conn.prepare_cached(
            "SELECT app, name, blocked, up_bps, from_min, to_min, days, bytes, period
             FROM profile_limits WHERE profile = ?1 ORDER BY app",
        )?;
        for profile in &mut profiles {
            profile.rules = rules
                .query_map([&profile.name], limit_row)?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(profiles)
    }

    /// Keep `rules` as the profile `name`. One of that name keeps its network.
    pub fn save_profile(&self, name: &str, rules: &[StoredLimit]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO profiles (name) VALUES (?1)
             ON CONFLICT (name) DO UPDATE SET name = excluded.name",
            [name],
        )?;
        tx.execute("DELETE FROM profile_limits WHERE profile = ?1", [name])?;
        for rule in rules {
            tx.execute(
                "INSERT OR REPLACE INTO profile_limits
                 (profile, app, name, blocked, up_bps, from_min, to_min, days, bytes, period)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    name,
                    rule.app,
                    rule.name,
                    rule.blocked,
                    rule.up_bps.map(crate::clamp),
                    rule.schedule.map(|s| s.from),
                    rule.schedule.map(|s| s.to),
                    rule.schedule.map(|s| s.days),
                    rule.quota.map(|q| crate::clamp(q.bytes)),
                    rule.quota
                        .map(|q| i64::from(q.period == crate::Period::Month)),
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Dropping a missing one is not an error.
    pub fn delete_profile(&self, name: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM profile_limits WHERE profile = ?1", [name])?;
        tx.execute("DELETE FROM profiles WHERE name = ?1", [name])?;
        tx.commit()?;
        Ok(())
    }

    /// Switch to profile `name` on `network` (its id and name), or on none. A
    /// network has one profile, and one set for a network counts as switched to
    /// there already. `false` when there is no such profile.
    pub fn set_profile_network(&self, name: &str, network: Option<(&str, &str)>) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        if let Some((id, _)) = network {
            tx.execute(
                "UPDATE profiles SET network = NULL, network_name = NULL WHERE network = ?1",
                [id],
            )?;
        }
        let found = tx.execute(
            "UPDATE profiles SET network = ?2, network_name = ?3 WHERE name = ?1",
            params![name, network.map(|n| n.0), network.map(|n| n.1)],
        )? > 0;
        if found {
            if let Some((id, _)) = network {
                tx.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES ('profile_network', ?1)",
                    [id],
                )?;
            }
            tx.commit()?;
        }
        Ok(found)
    }

    /// Change many limits at once: all of it or none.
    pub fn replace_limits(&self, put: &[StoredLimit], delete: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for app in delete {
            tx.execute("DELETE FROM limit_schedules WHERE app = ?1", [app])?;
            tx.execute("DELETE FROM limit_quotas WHERE app = ?1", [app])?;
            tx.execute("DELETE FROM limits WHERE app = ?1", [app])?;
        }
        for limit in put {
            write_limit(&tx, limit)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The network whose profile was switched to last.
    pub fn profile_network(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'profile_network'",
                [],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_profile_network_used(&self, network: Option<&str>) -> Result<()> {
        match network {
            Some(id) => self.conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('profile_network', ?1)",
                [id],
            )?,
            None => self
                .conn
                .execute("DELETE FROM settings WHERE key = 'profile_network'", [])?,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Period, Quota, Schedule};

    fn rule(app: &str) -> StoredLimit {
        StoredLimit {
            app: app.to_owned(),
            name: "A".to_owned(),
            blocked: true,
            up_bps: Some(1_000),
            schedule: Some(Schedule {
                from: 60,
                to: 120,
                days: 3,
            }),
            quota: Some(Quota {
                bytes: 5,
                period: Period::Month,
            }),
        }
    }

    #[test]
    fn a_profile_keeps_everything_of_its_limits() {
        let s = Store::open_in_memory().unwrap();
        let plain = StoredLimit {
            schedule: None,
            quota: None,
            up_bps: None,
            ..rule("b")
        };
        s.save_profile("Home", &[rule("a"), plain.clone()]).unwrap();
        assert!(s
            .set_profile_network("home", Some(("id1", "Wi-Fi")))
            .unwrap());
        let found = s.profiles().unwrap();
        assert_eq!(found[0].rules, [rule("a"), plain.clone()]);
        assert_eq!(found[0].network, Some(("id1".into(), "Wi-Fi".into())));
        // Saved again under the same name, it replaces the rules only.
        s.save_profile("HOME", std::slice::from_ref(&plain))
            .unwrap();
        let found = s.profiles().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].rules, [plain]);
        assert!(found[0].network.is_some());
        // A network has one profile.
        s.save_profile("Phone", &[]).unwrap();
        assert!(s
            .set_profile_network("Phone", Some(("id1", "Wi-Fi")))
            .unwrap());
        assert!(!s
            .set_profile_network("Nope", Some(("id1", "Wi-Fi")))
            .unwrap());
        let found = s.profiles().unwrap();
        assert_eq!(found.iter().filter(|p| p.network.is_some()).count(), 1);
        s.delete_profile("home").unwrap();
        assert_eq!(s.profiles().unwrap().len(), 1);
    }

    #[test]
    fn many_limits_change_together() {
        let s = Store::open_in_memory().unwrap();
        s.put_limit(&rule("a")).unwrap();
        s.replace_limits(&[rule("b")], &["a".to_owned()]).unwrap();
        // Setting a network counts as switched to there.
        s.save_profile("P", &[]).unwrap();
        s.set_profile_network("P", Some(("n", "N"))).unwrap();
        assert_eq!(s.profile_network().unwrap().as_deref(), Some("n"));
        s.set_profile_network_used(None).unwrap();
        assert_eq!(s.limits().unwrap(), [rule("b")]);
        assert_eq!(s.profile_network().unwrap(), None);
        s.set_profile_network_used(Some("x")).unwrap();
        assert_eq!(s.profile_network().unwrap().as_deref(), Some("x"));
        s.set_profile_network_used(None).unwrap();
        assert_eq!(s.profile_network().unwrap(), None);
    }
}
