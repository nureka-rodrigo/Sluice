//! What has been added to counters that only grow, since they were last read.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// A counter that has not moved for this long is dropped.
const IDLE: Duration = Duration::from_secs(60);

struct Last<V> {
    value: V,
    moved: Instant,
}

/// The values of counters at the last reading.
pub struct Counters<K, V> {
    last: HashMap<K, Last<V>>,
}

impl<K, V> Default for Counters<K, V> {
    fn default() -> Self {
        Self {
            last: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Copy, V: Copy + Eq + Default> Counters<K, V> {
    /// Notes that `key` stands at `value`. When it has moved, the value before
    /// is returned, which is zero for a new one.
    pub fn read(&mut self, key: K, value: V, now: Instant) -> Option<V> {
        let last = self.last.entry(key).or_insert(Last {
            value: V::default(),
            moved: now,
        });
        if last.value == value {
            return None;
        }
        last.moved = now;
        Some(std::mem::replace(&mut last.value, value))
    }

    /// Forgets the counters that have been idle, and returns their keys so
    /// that the counters themselves can go too.
    pub fn take_idle(&mut self, now: Instant) -> Vec<K> {
        self.last
            .extract_if(|_, last| now.saturating_duration_since(last.moved) >= IDLE)
            .map(|(key, _)| key)
            .collect()
    }
}

/// How far a counter moved. One that went back was dropped and started again.
pub fn moved(before: u64, now: u64) -> u64 {
    now.checked_sub(before).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_moved_is_told_and_only_once() {
        let mut counters = Counters::default();
        let start = Instant::now();
        assert_eq!(counters.read(1, 100u64, start), Some(0));
        assert_eq!(counters.read(1, 100, start), None);
        assert_eq!(counters.read(1, 130, start), Some(100));
        assert_eq!(moved(100, 130), 30);
        assert_eq!(moved(130, 20), 20);
    }

    #[test]
    fn idle_counters_go_and_start_over() {
        let mut counters = Counters::default();
        let start = Instant::now();
        counters.read(1, 5u64, start);
        counters.read(2, 5, start);
        let later = start + IDLE;
        counters.read(2, 6, later);
        assert_eq!(counters.take_idle(later), vec![1]);
        assert!(counters.take_idle(later).is_empty());
        assert_eq!(counters.read(1, 7, later), Some(0));
    }
}
