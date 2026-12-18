//! Fixed-capacity per-flow byte table filled by the ETW callback.

use std::collections::HashMap;
use std::sync::Mutex;

use sluice_core::{Direction, FlowDelta, FlowKey};

/// Most distinct flows held between two drains. Flows past it are not
/// tracked (their bytes still reach the per-app accumulator) and are counted
/// instead.
pub const FLOW_CAPACITY: usize = 8_192;

struct Inner {
    /// `(down, up)` bytes per flow. Created with [`FLOW_CAPACITY`] slots and
    /// never inserted into once `len` reaches it, so it never reallocates.
    flows: HashMap<FlowKey, (u64, u64)>,
    /// Packets of flows that did not fit since the last drain. The daemon
    /// reports this, plus rows its tracker had no room for, as `untracked`.
    untracked: u32,
}

/// Sums bytes per flow between drains. Written from the ETW callback thread,
/// drained by the daemon's 1 Hz loop.
pub struct FlowTable {
    inner: Mutex<Inner>,
}

impl Default for FlowTable {
    fn default() -> Self {
        Self {
            inner: Mutex::new(Inner {
                flows: HashMap::with_capacity(FLOW_CAPACITY),
                untracked: 0,
            }),
        }
    }
}

impl FlowTable {
    /// Adds `bytes` to the flow. Does not allocate: a new key is inserted
    /// only while the table has room, otherwise the `untracked` count rises.
    pub fn add(&self, key: FlowKey, direction: Direction, bytes: u64) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let Inner { flows, untracked } = &mut *guard;
        let slot = if flows.len() < FLOW_CAPACITY {
            flows.entry(key).or_insert((0, 0))
        } else if let Some(slot) = flows.get_mut(&key) {
            slot
        } else {
            *untracked = untracked.saturating_add(1);
            return;
        };
        let counter = match direction {
            Direction::Down => &mut slot.0,
            Direction::Up => &mut slot.1,
        };
        *counter = counter.saturating_add(bytes);
    }

    /// Appends the accumulated deltas to `out`, resets the table (keeping its
    /// capacity), and returns how many packets belonged to flows the full
    /// table could not hold since the last drain (packets, not distinct
    /// flows).
    ///
    /// Holds the table's lock while extending `out`, so pass a cleared,
    /// reused `Vec` that already has room, never a fresh one.
    pub fn drain_into(&self, out: &mut Vec<FlowDelta>) -> u32 {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        out.extend(
            inner
                .flows
                .drain()
                .map(|(key, (down, up))| FlowDelta { key, down, up }),
        );
        std::mem::take(&mut inner.untracked)
    }

    #[cfg(test)]
    fn capacity(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .flows
            .capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sluice_core::Protocol;

    fn key(n: u32) -> FlowKey {
        FlowKey {
            pid: 100,
            protocol: Protocol::Tcp,
            local_port: (n % 60_000) as u16,
            remote_ip: std::net::Ipv4Addr::from(0x0800_0000 + n).into(),
            remote_port: 443,
        }
    }

    #[test]
    fn flows_sum_per_key_and_drain() {
        let table = FlowTable::default();
        table.add(key(1), Direction::Down, 100);
        table.add(key(1), Direction::Down, 50);
        table.add(key(1), Direction::Up, 7);
        table.add(key(2), Direction::Up, 9);
        let mut out = Vec::new();
        assert_eq!(table.drain_into(&mut out), 0);
        out.sort_by_key(|d| d.key.local_port);
        assert_eq!(
            out,
            vec![
                FlowDelta {
                    key: key(1),
                    down: 150,
                    up: 7
                },
                FlowDelta {
                    key: key(2),
                    down: 0,
                    up: 9
                },
            ]
        );
        out.clear();
        assert_eq!(table.drain_into(&mut out), 0);
        assert!(out.is_empty());
    }

    #[test]
    fn flow_table_full_counts_untracked() {
        let table = FlowTable::default();
        for n in 0..FLOW_CAPACITY as u32 {
            table.add(key(n), Direction::Down, 1);
        }
        for n in 0..10 {
            table.add(key(FLOW_CAPACITY as u32 + n), Direction::Down, 1);
        }
        // A flow already in the table still counts when the table is full.
        table.add(key(0), Direction::Down, 5);
        let mut out = Vec::new();
        assert_eq!(table.drain_into(&mut out), 10);
        assert_eq!(out.len(), FLOW_CAPACITY);
        assert_eq!(out.iter().find(|d| d.key == key(0)).unwrap().down, 6);
        out.clear();
        assert_eq!(table.drain_into(&mut out), 0);
        // Room again after the drain.
        table.add(key(FLOW_CAPACITY as u32), Direction::Up, 3);
        assert_eq!(table.drain_into(&mut out), 0);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn flow_table_does_not_grow() {
        let table = FlowTable::default();
        let before = table.capacity();
        assert!(before >= FLOW_CAPACITY);
        for i in 0..100_000u32 {
            table.add(key(i % FLOW_CAPACITY as u32), Direction::Up, 1);
        }
        assert_eq!(table.capacity(), before);
        let mut out = Vec::new();
        table.drain_into(&mut out);
        assert_eq!(out.len(), FLOW_CAPACITY);
        assert_eq!(table.capacity(), before);
    }
}
