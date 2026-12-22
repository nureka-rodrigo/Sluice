//! Linux limiter backend: cgroup v2 + tc HTB (egress), IFB (ingress),
//! nftables (block). Stub until after the Windows v1 release.

#![cfg(target_os = "linux")]

use sluice_core::{AppId, Applied, Error, LimitRule, Limiter, LimiterCaps, Problems, Result};

#[derive(Debug, Default)]
pub struct TcLimiter {
    _private: (),
}

impl TcLimiter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Limiter for TcLimiter {
    fn capabilities(&self) -> LimiterCaps {
        LimiterCaps::default()
    }

    fn apply(&mut self, _rule: &LimitRule) -> Result<()> {
        Err(Error::Unsupported(
            "Linux limiting comes after the Windows v1 release",
        ))
    }

    fn remove(&mut self, _app: &AppId) -> Result<()> {
        Ok(())
    }

    fn applied(&mut self) -> Result<Vec<Applied>> {
        Ok(Vec::new())
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        Ok(Vec::new())
    }

    fn problems(&mut self) -> Problems {
        Problems::default()
    }
}
