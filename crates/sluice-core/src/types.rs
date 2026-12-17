use serde::{Deserialize, Serialize};

/// OS process id.
pub type Pid = u32;

/// Traffic direction, from the point of view of the local machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Tcp,
    Udp,
}

/// Bytes seen for one process since the previous drain of a capture backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteDelta {
    pub pid: Pid,
    pub direction: Direction,
    pub protocol: Protocol,
    pub bytes: u64,
}

/// Identity of an "app": the normalised executable path, so every process of
/// a multi-process app (for example a browser) groups into one row.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct AppId(pub String);

/// Transfer rate in bytes per second.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rate {
    pub up_bps: u64,
    pub down_bps: u64,
}

/// A per-app rule. `None` means "no cap" for that direction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitRule {
    pub app: AppId,
    pub up_bps: Option<u64>,
    pub down_bps: Option<u64>,
    pub blocked: bool,
}

/// An app as shown to the user: its identity plus a display name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub app: AppId,
    pub name: String,
}

impl AppInfo {
    /// The kernel and other system PIDs that have no executable path.
    pub fn system() -> Self {
        Self {
            app: AppId("system".to_owned()),
            name: "System".to_owned(),
        }
    }

    /// A process that exited or denied access before it could be resolved.
    pub fn unknown() -> Self {
        Self {
            app: AppId("unknown".to_owned()),
            name: "Unknown".to_owned(),
        }
    }
}
