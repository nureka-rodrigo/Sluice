//! Linux capture backend: eBPF, loaded with aya, and `/proc`.
//!
//! What only reads text or bytes ([`counters`], [`dns`], [`procnet`] and
//! [`programs`]) builds on every OS, so its tests run everywhere.

pub mod counters;
pub mod dns;
#[cfg(target_os = "linux")]
mod ebpf;
#[cfg(target_os = "linux")]
pub mod process;
pub mod procnet;
pub mod programs;
#[cfg(target_os = "linux")]
mod tables;

#[cfg(target_os = "linux")]
pub use ebpf::{EbpfCapture, EbpfConnections};
