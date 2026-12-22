//! Windows limiter backend.
//!
//! Block is a pair of Windows Firewall rules on the program's path. Upload
//! caps (QoS policies) come next. No driver: apps without a rule are never
//! touched.

#![cfg(windows)]

mod firewall;

pub use firewall::WindowsLimiter;
