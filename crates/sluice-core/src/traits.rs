use std::collections::HashSet;
use std::net::IpAddr;

use crate::net::{FlowDelta, TableRow};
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
    /// Apps whose rules from Sluice are complete in the OS now.
    fn applied(&mut self) -> Result<Vec<AppId>>;
    /// Every app Sluice has any rule for in the OS, working or not.
    fn owned(&mut self) -> Result<Vec<AppId>>;
    /// Why rules would have no effect on this PC now, as text for the user.
    fn problem(&mut self) -> Option<String>;
}

/// Maps a PID to the app it belongs to.
pub trait AppResolver: Send {
    /// Never fails: a PID that cannot be resolved maps to [`AppInfo::unknown`].
    fn resolve(&mut self, pid: Pid) -> AppInfo;
}

/// Per-flow detail behind the Connections screen: flow byte deltas, the OS
/// connection tables, and host names learned from DNS.
pub trait ConnectionSource: Send {
    /// Flow byte deltas since the last call; returns how many packets belonged to flows the table could not hold.
    fn drain_flows(&mut self, out: &mut Vec<FlowDelta>) -> Result<u32>;
    /// Current TCP and UDP owner tables.
    fn table(&mut self, out: &mut Vec<TableRow>) -> Result<()>;
    /// Name an app looked up for `ip` (by `pid` first, then any app), if known.
    fn host_name(&self, pid: Pid, ip: IpAddr) -> Option<String>;
    /// Age out names; `live` are IPs with a live flow, whose names are kept. Default: nothing.
    fn expire_names(&mut self, _live: &HashSet<IpAddr>) {}
}
