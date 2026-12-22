//! Windows limiter backend.
//!
//! A block is a pair of Windows Firewall rules on the program's path. An
//! upload cap is a Windows QoS policy on it. No driver: apps without a limit
//! are never touched.

#![cfg(windows)]

mod com;
mod deadline;
mod each;
mod firewall;
mod limiter;
mod network;
mod qos;

pub use limiter::{lockdown_state, WindowsLimiter};
pub use network::{connected_networks, private_devices, Device, Network};

#[cfg(test)]
mod testing {
    use sluice_core::AppId;

    /// A group of this test's own, so real rules are never touched.
    pub fn group(label: &str) -> String {
        format!("SluiceTest-{label}-{}", std::process::id())
    }

    pub fn app() -> AppId {
        AppId(r"c:\sluice-test\no such program.exe".into())
    }

    /// Changing rules needs admin. CI runs elevated, so there a skip would
    /// hide a test that never ran.
    pub fn elevated_or_skip() -> bool {
        let yes = sluice_ipc::transport::is_elevated().unwrap();
        if !yes {
            assert!(
                std::env::var_os("SLUICE_TEST_SERVICE").is_none_or(|v| v != "1"),
                "SLUICE_TEST_SERVICE=1 but this process is not elevated"
            );
            eprintln!("skipped: needs an elevated terminal");
        }
        yes
    }
}
