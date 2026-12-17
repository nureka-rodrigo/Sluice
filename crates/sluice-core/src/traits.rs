use crate::types::{AppId, AppInfo, ByteDelta, LimitRule, Pid};
use crate::Result;

/// A source of per-process byte counts (ETW on Windows, eBPF on Linux).
pub trait Capture: Send {
    /// Append every byte delta observed since the previous call to `out`.
    fn drain(&mut self, out: &mut Vec<ByteDelta>) -> Result<()>;
}

/// What a limiter backend can do on this machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LimiterCaps {
    pub upload: bool,
    pub download: bool,
    pub block: bool,
}

/// Applies per-app rate caps and blocks (QoS/WinDivert/WFP on Windows,
/// tc/nftables on Linux).
pub trait Limiter: Send {
    fn capabilities(&self) -> LimiterCaps;
    /// Create or replace the rule for `rule.app`.
    fn apply(&mut self, rule: &LimitRule) -> Result<()>;
    /// Remove any rule for `app`. Removing a missing rule is not an error.
    fn remove(&mut self, app: &AppId) -> Result<()>;
}

/// Maps a PID to the app it belongs to.
pub trait AppResolver: Send {
    /// Never fails: a PID that cannot be resolved maps to [`AppInfo::unknown`].
    fn resolve(&mut self, pid: Pid) -> AppInfo;
}
