//! Linux capture backend: eBPF (aya) with a procfs/pcap fallback.
//!
//! Stub until after the Windows v1 release. It exists so the workspace and
//! CI keep the cross-platform seams honest.

#![cfg(target_os = "linux")]

pub mod process;

use std::net::IpAddr;

use sluice_core::{ByteDelta, Capture, ConnectionSource, Error, FlowDelta, Pid, Result, TableRow};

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

/// Connection source with nothing in it, until the Linux backend exists.
#[derive(Debug, Default)]
pub struct EmptyConnections;

impl ConnectionSource for EmptyConnections {
    fn drain_flows(&mut self, _out: &mut Vec<FlowDelta>) -> Result<u32> {
        Ok(0)
    }

    fn table(&mut self, _out: &mut Vec<TableRow>) -> Result<()> {
        Ok(())
    }

    fn host_name(&self, _pid: Pid, _ip: IpAddr) -> Option<String> {
        None
    }
}
