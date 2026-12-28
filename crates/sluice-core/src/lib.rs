//! Core of Sluice: shared types, the traits that isolate each OS backend,
//! and the rate engine that turns byte deltas into per-second rates.
//!
//! This crate never touches OS APIs.

pub mod desktop;
pub mod limit;
pub mod names;
pub mod net;
pub mod rate;
pub mod traits;
pub mod types;

pub use desktop::{DesktopEntry, Programs};
pub use limit::{
    limitable, lower_path, profile_name_ok, version_key, Limit, Period, Quota, Schedule,
    MAX_CAP_BPS, MAX_PROFILES, MAX_QUOTA, MIN_CAP_BPS, MIN_QUOTA,
};
pub use names::NameCache;
pub use net::{
    canonical, is_local_network, traffic_kind, FlowDelta, FlowKey, TableRow, TableState, OTHER_KIND,
};
pub use rate::{Counter, RateEngine};
pub use traits::{
    AppResolver, Applied, Capture, ConnectionSource, Limiter, LimiterCaps, Lockdown, Problems,
};
pub use types::{AppId, AppInfo, ByteDelta, Direction, Pid, Protocol, Rate};

/// Errors shared by every backend.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The backend does not support this operation on this OS or build.
    #[error("not supported: {0}")]
    Unsupported(&'static str),
    /// The OS backend failed.
    #[error("backend error: {0}")]
    Backend(String),
}

pub type Result<T> = std::result::Result<T, Error>;
