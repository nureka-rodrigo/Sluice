//! Shared per-process byte accumulator filled by the ETW callback.

use std::collections::HashMap;
use std::sync::Mutex;

use sluice_core::{ByteDelta, Direction, Pid, Protocol};

/// Sums bytes per (pid, direction, protocol) between drains. Written from the
/// ETW callback thread, drained by the daemon's 1 Hz loop.
#[derive(Debug, Default)]
pub struct Accumulator {
    map: Mutex<HashMap<(Pid, Direction, Protocol), u64>>,
}

impl Accumulator {
    pub fn add(&self, pid: Pid, direction: Direction, protocol: Protocol, bytes: u64) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let slot = map.entry((pid, direction, protocol)).or_insert(0);
        *slot = slot.saturating_add(bytes);
    }

    /// Appends the accumulated deltas to `out` and resets the counters.
    /// `HashMap::drain` keeps the map's capacity, so steady state does not
    /// allocate in the callback.
    pub fn drain_into(&self, out: &mut Vec<ByteDelta>) {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        out.extend(
            map.drain()
                .map(|((pid, direction, protocol), bytes)| ByteDelta {
                    pid,
                    direction,
                    protocol,
                    bytes,
                }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::{ByteDelta, Direction, Protocol};

    #[test]
    fn drain_sums_per_key_and_empties() {
        let acc = Accumulator::default();
        acc.add(7, Direction::Up, Protocol::Udp, 100);
        acc.add(7, Direction::Up, Protocol::Udp, 50);
        acc.add(7, Direction::Down, Protocol::Tcp, 10);
        let mut out = Vec::new();
        acc.drain_into(&mut out);
        out.sort_by_key(|d| d.bytes);
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[1],
            ByteDelta {
                pid: 7,
                direction: Direction::Up,
                protocol: Protocol::Udp,
                bytes: 150
            }
        );
        out.clear();
        acc.drain_into(&mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn add_saturates() {
        let acc = Accumulator::default();
        acc.add(1, Direction::Down, Protocol::Tcp, u64::MAX);
        acc.add(1, Direction::Down, Protocol::Tcp, 1);
        let mut out = Vec::new();
        acc.drain_into(&mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].bytes, u64::MAX);
    }
}
