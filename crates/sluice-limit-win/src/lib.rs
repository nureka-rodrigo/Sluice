//! Windows limiter backend.
//!
//! v1: per-app QoS policies (`New-NetQosPolicy -ThrottleRateActionBitsPerSecond`),
//! upload only, no driver. Block via a firewall rule on the app path.
//! v1.x: optional WinDivert driver for download caps. Rule: only packets of
//! apps that have a cap are diverted; uncapped apps (games) never pass
//! through user mode, so Sluice adds no latency to them.

#![cfg(windows)]

use sluice_core::{AppId, Error, LimitRule, Limiter, LimiterCaps, Result};

/// QoS-policy limiter. Not implemented yet (phase 4).
#[derive(Debug, Default)]
pub struct QosLimiter {
    _private: (),
}

impl QosLimiter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Limiter for QosLimiter {
    fn capabilities(&self) -> LimiterCaps {
        LimiterCaps {
            upload: true,
            download: false,
            block: true,
        }
    }

    fn apply(&mut self, rule: &LimitRule) -> Result<()> {
        tracing::warn!(app = %rule.app.0, "QoS limiter not implemented yet");
        Err(Error::Unsupported("QoS limiter not implemented yet"))
    }

    fn remove(&mut self, _app: &AppId) -> Result<()> {
        Ok(())
    }

    fn applied(&mut self) -> Result<Vec<AppId>> {
        Ok(Vec::new())
    }

    fn problem(&mut self) -> Option<String> {
        None
    }
}
