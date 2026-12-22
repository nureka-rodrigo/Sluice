//! Blocks and caps together, behind the [`Limiter`] the service uses.

use std::collections::{BTreeMap, BTreeSet};

use sluice_core::{AppId, Applied, Limiter, LimiterCaps, Lockdown, Problems, Result};

use crate::firewall::Firewall;
use crate::qos::Qos;

/// The rule group of the installed service.
const GROUP: &str = "Sluice";

/// What the installed service has cut off, read from Windows itself, so it is
/// known with the service stopped. Needs no admin.
pub fn lockdown_state() -> Result<Lockdown> {
    Firewall::new(GROUP).lockdown_state()
}

/// Blocks apps with Windows Firewall rules and caps their uploads with
/// Windows QoS policies.
#[derive(Debug)]
pub struct WindowsLimiter {
    firewall: Firewall,
    qos: Qos,
}

impl WindowsLimiter {
    pub fn new() -> Self {
        Self::with_group(GROUP)
    }

    /// Keep rules in another group. Tests use this to stay away from real ones.
    pub fn with_group(group: &str) -> Self {
        Self {
            firewall: Firewall::new(group),
            qos: Qos::new(group),
        }
    }

    /// Delete every block and cap of the group, and say how many there were.
    /// A failure in one kind does not keep the other in place.
    pub fn remove_all(&mut self) -> Result<usize> {
        let blocks = self.firewall.remove_all();
        let caps = self.qos.remove_all();
        Ok(blocks? + caps?)
    }

    /// Caps that cannot be read count as none here. [`Limiter::problems`]
    /// says why, and blocks still work.
    fn caps(&mut self) -> Vec<(AppId, u64)> {
        self.qos.caps().unwrap_or_default()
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
            upload: true,
            download: false,
            block: true,
        }
    }

    fn set_block(&mut self, app: &AppId, blocked: bool) -> Result<()> {
        if blocked {
            self.firewall.block(app)
        } else {
            self.firewall.unblock(app)
        }
    }

    fn set_cap(&mut self, app: &AppId, up_bps: Option<u64>) -> Result<()> {
        match up_bps {
            Some(rate) => self.qos.set(app, rate),
            None => self.qos.remove(app),
        }
    }

    fn set_lockdown(&mut self, on: bool) -> Result<()> {
        self.firewall.lockdown(on)
    }

    fn lockdown_state(&mut self) -> Result<Lockdown> {
        self.firewall.lockdown_state()
    }

    fn remove(&mut self, app: &AppId) -> Result<()> {
        let block = self.firewall.unblock(app);
        let cap = self.qos.remove(app);
        block.and(cap)
    }

    fn applied(&mut self, caps: bool) -> Result<Vec<Applied>> {
        let none = |app: &AppId| Applied {
            app: app.clone(),
            blocked: false,
            up_bps: None,
        };
        let mut all = BTreeMap::new();
        for app in self.firewall.blocked()? {
            all.entry(app.clone()).or_insert_with(|| none(&app)).blocked = true;
        }
        let caps = if caps { self.caps() } else { Vec::new() };
        for (app, rate) in caps {
            all.entry(app.clone()).or_insert_with(|| none(&app)).up_bps = Some(rate);
        }
        Ok(all.into_values().collect())
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        let mut all: BTreeSet<AppId> = self.firewall.owned()?.into_iter().collect();
        all.extend(self.caps().into_iter().map(|(app, _)| app));
        Ok(all.into_iter().collect())
    }

    fn problems(&mut self, caps: bool) -> Problems {
        Problems {
            block: self.firewall.problem(),
            cap: if caps { self.qos.problem() } else { None },
        }
    }
}

#[cfg(test)]
mod tests {
    use sluice_core::{Applied, Limiter};

    use super::*;
    use crate::testing::{app, elevated_or_skip, group};

    fn limiter(label: &str) -> WindowsLimiter {
        WindowsLimiter::with_group(&group(label))
    }

    #[test]
    fn a_block_appears_is_listed_and_goes_away() {
        if !elevated_or_skip() {
            return;
        }
        let mut limiter = limiter("block");
        let app = app();
        limiter.set_block(&app, true).unwrap();
        limiter.set_block(&app, true).unwrap(); // no duplicates
        let blocked = Applied {
            app: app.clone(),
            blocked: true,
            up_bps: None,
        };
        assert_eq!(limiter.applied(true).unwrap(), vec![blocked]);
        assert_eq!(limiter.remove_all().unwrap(), 2);
        assert!(limiter.applied(true).unwrap().is_empty());

        limiter.set_block(&app, true).unwrap();
        limiter.set_block(&app, false).unwrap();
        assert_eq!(limiter.remove_all().unwrap(), 0);
    }

    #[test]
    fn a_rule_sets_both_kinds_and_clearing_one_keeps_the_other() {
        if !elevated_or_skip() {
            return;
        }
        let mut limiter = limiter("both");
        let app = app();
        let held = |blocked| {
            vec![Applied {
                app: app.clone(),
                blocked,
                up_bps: Some(125_000),
            }]
        };
        limiter.set_block(&app, true).unwrap();
        limiter.set_cap(&app, Some(125_000)).unwrap();
        assert_eq!(limiter.applied(true).unwrap(), held(true));
        limiter.set_block(&app, false).unwrap();
        assert_eq!(limiter.applied(true).unwrap(), held(false));
        limiter.remove(&app).unwrap();
        assert!(limiter.owned().unwrap().is_empty());
    }
}
