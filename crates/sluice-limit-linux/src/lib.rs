//! Linux limiter backend: eBPF on the root cgroup, loaded with aya.
//!
//! No firewall rules are added or changed, and nothing is loaded while there
//! is no limit. What is loaded is pinned, so it stays in force while the
//! service is stopped, until the PC restarts.

#[cfg(target_os = "linux")]
mod kernel;
#[cfg(target_os = "linux")]
mod limiter;
pub mod networks;

#[cfg(target_os = "linux")]
pub use limiter::{lift_lockdown, LinuxLimiter};
