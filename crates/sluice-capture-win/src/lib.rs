//! Windows capture backend.
//!
//! Plan: consume the `Microsoft-Windows-Kernel-Network` ETW provider with
//! `ferrisetw` (TCP/UDP send and receive events carry PID and size), and
//! read connection tables with `GetExtendedTcpTable` / `GetExtendedUdpTable`.
//! Needs administrator rights, so it only runs inside `sluiced`.

#![cfg(windows)]

pub mod accumulator;
pub mod events;

use sluice_core::{ByteDelta, Capture, Error, Result};

/// ETW-based per-process byte counter. Not implemented yet (phase 0 spike).
#[derive(Debug, Default)]
pub struct EtwCapture {
    _private: (),
}

impl EtwCapture {
    pub fn new() -> Result<Self> {
        tracing::warn!("ETW capture is not implemented yet");
        Ok(Self::default())
    }
}

impl Capture for EtwCapture {
    fn drain(&mut self, _out: &mut Vec<ByteDelta>) -> Result<()> {
        Err(Error::Unsupported("ETW capture not implemented yet"))
    }
}
