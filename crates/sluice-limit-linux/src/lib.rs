//! Linux limiter backend: cgroup v2 + tc HTB (egress), IFB (ingress),
//! nftables (block). Stub until after the Windows v1 release.

#![cfg(target_os = "linux")]

use sluice_core::{AppId, Applied, Error, Limiter, LimiterCaps, Problems, Result};

const LATER: &str = "Linux limiting comes after the Windows v1 release";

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

    fn set_block(&mut self, _app: &AppId, _blocked: bool) -> Result<()> {
        Err(Error::Unsupported(LATER))
    }

    fn set_cap(&mut self, _app: &AppId, _up_bps: Option<u64>) -> Result<()> {
        Err(Error::Unsupported(LATER))
    }

    fn remove(&mut self, _app: &AppId) -> Result<()> {
        Ok(())
    }

    fn applied(&mut self, _caps: bool) -> Result<Vec<Applied>> {
        Ok(Vec::new())
    }

    fn owned(&mut self) -> Result<Vec<AppId>> {
        Ok(Vec::new())
    }

    fn problems(&mut self, _caps: bool) -> Problems {
        Problems::default()
    }
}
