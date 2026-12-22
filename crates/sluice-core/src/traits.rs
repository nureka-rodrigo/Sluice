use std::collections::HashSet;
use std::net::IpAddr;

use crate::net::{FlowDelta, TableRow};
use crate::types::{AppId, AppInfo, ByteDelta, Pid};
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

/// What one app has in the OS now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub app: AppId,
    pub blocked: bool,
    /// Upload cap in bytes per second.
    pub up_bps: Option<u64>,
}

/// Why limits of each kind would have no effect on this PC now, as text for
/// the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    pub block: Option<String>,
    pub cap: Option<String>,
}

/// How much of the network a lockdown has cut off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lockdown {
    #[default]
    Off,
    /// One direction only.
    Partial,
    On,
}

/// Applies per-app rate caps and blocks (QoS/WinDivert/WFP on Windows,
/// tc/nftables on Linux).
pub trait Limiter: Send {
    fn capabilities(&self) -> LimiterCaps;
    /// Block `app`, or lift its block. Its cap is left as it is.
    fn set_block(&mut self, app: &AppId, blocked: bool) -> Result<()>;
    /// Cap `app`'s upload in bytes per second, or lift its cap. Its block is
    /// left as it is.
    fn set_cap(&mut self, app: &AppId, up_bps: Option<u64>) -> Result<()>;
    /// Cut every program off from the network, or lift that. Per-app rules
    /// are left as they are.
    fn set_lockdown(&mut self, on: bool) -> Result<()> {
        if on {
            return Err(crate::Error::Unsupported("lockdown"));
        }
        Ok(())
    }
    /// How much is cut off now.
    fn lockdown_state(&mut self) -> Result<Lockdown> {
        Ok(Lockdown::Off)
    }
    /// Remove every rule for `app`. Removing a missing rule is not an error.
    fn remove(&mut self, app: &AppId) -> Result<()>;
    /// What each app has from Sluice and in effect in the OS. A block with
    /// only some of its rules is not listed. With `caps` false nothing about
    /// caps is read and none is listed: reading them costs, and they matter
    /// only to someone who has one.
    fn applied(&mut self, caps: bool) -> Result<Vec<Applied>>;
    /// Every app Sluice has any rule for in the OS, working or not.
    fn owned(&mut self) -> Result<Vec<AppId>>;
    /// Why limits would have no effect now. `caps` as in [`Limiter::applied`].
    fn problems(&mut self, caps: bool) -> Problems;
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
