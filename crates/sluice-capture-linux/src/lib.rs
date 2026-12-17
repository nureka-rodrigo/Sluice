//! Linux capture backend: eBPF (aya) with a procfs/pcap fallback.
//!
//! Stub until after the Windows v1 release. It exists so the workspace and
//! CI keep the cross-platform seams honest.

#![cfg(target_os = "linux")]

pub mod process;

use sluice_core::{ByteDelta, Capture, Error, Result};

#[derive(Debug, Default)]
pub struct EbpfCapture {
    _private: (),
}

impl EbpfCapture {
    pub fn new() -> Result<Self> {
        Ok(Self::default())
    }
}

impl Capture for EbpfCapture {
    fn drain(&mut self, _out: &mut Vec<ByteDelta>) -> Result<()> {
        Err(Error::Unsupported(
            "Linux capture comes after the Windows v1 release",
        ))
    }
}
