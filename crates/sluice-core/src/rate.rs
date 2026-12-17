use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::types::{Direction, Rate};

/// Byte totals in each direction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counter {
    pub up: u64,
    pub down: u64,
}

impl Counter {
    pub fn add(&mut self, direction: Direction, bytes: u64) {
        match direction {
            Direction::Up => self.up = self.up.saturating_add(bytes),
            Direction::Down => self.down = self.down.saturating_add(bytes),
        }
    }
}

/// Accumulates byte deltas per key (pid or app) and turns them into rates
/// each time [`RateEngine::tick`] is called.
pub struct RateEngine<K> {
    pending: HashMap<K, Counter>,
    totals: HashMap<K, Counter>,
}

impl<K: Eq + Hash + Clone> Default for RateEngine<K> {
    fn default() -> Self {
        Self {
            pending: HashMap::new(),
            totals: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash + Clone> RateEngine<K> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, key: K, direction: Direction, bytes: u64) {
        self.totals
            .entry(key.clone())
            .or_default()
            .add(direction, bytes);
        self.pending.entry(key).or_default().add(direction, bytes);
    }

    /// Rates for every key that moved bytes since the previous tick, given
    /// the time that has passed since then. Keys with no traffic are left
    /// out (their rate is zero). A zero `elapsed` returns nothing and keeps
    /// the pending bytes for the next tick.
    pub fn tick(&mut self, elapsed: Duration) -> Vec<(K, Rate)> {
        let secs = elapsed.as_secs_f64();
        if secs <= 0.0 {
            return Vec::new();
        }
        let per_sec = |bytes: u64| (bytes as f64 / secs).round() as u64;
        self.pending
            .drain()
            .map(|(key, c)| {
                let rate = Rate {
                    up_bps: per_sec(c.up),
                    down_bps: per_sec(c.down),
                };
                (key, rate)
            })
            .collect()
    }

    /// All bytes recorded for `key` since the engine was created.
    pub fn total(&self, key: &K) -> Counter {
        self.totals.get(key).copied().unwrap_or_default()
    }

    /// All bytes recorded for every key since the engine was created
    /// (saturating).
    pub fn grand_total(&self) -> Counter {
        self.totals
            .values()
            .fold(Counter::default(), |sum, c| Counter {
                up: sum.up.saturating_add(c.up),
                down: sum.down.saturating_add(c.down),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate_of(rates: &[(u32, Rate)], key: u32) -> Rate {
        rates
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, r)| *r)
            .unwrap_or_default()
    }

    #[test]
    fn one_second_window_gives_bytes_per_second() {
        let mut engine = RateEngine::new();
        engine.record(7, Direction::Up, 1_000);
        engine.record(7, Direction::Down, 4_000);
        engine.record(7, Direction::Down, 1_000);

        let rates = engine.tick(Duration::from_secs(1));

        assert_eq!(
            rate_of(&rates, 7),
            Rate {
                up_bps: 1_000,
                down_bps: 5_000
            }
        );
    }

    #[test]
    fn half_second_window_doubles_the_rate() {
        let mut engine = RateEngine::new();
        engine.record(1, Direction::Down, 500);

        let rates = engine.tick(Duration::from_millis(500));

        assert_eq!(rate_of(&rates, 1).down_bps, 1_000);
    }

    #[test]
    fn tick_resets_window_but_keeps_totals() {
        let mut engine = RateEngine::new();
        engine.record(1, Direction::Up, 300);
        engine.tick(Duration::from_secs(1));

        let rates = engine.tick(Duration::from_secs(1));

        assert!(rates.is_empty());
        assert_eq!(engine.total(&1), Counter { up: 300, down: 0 });
    }

    #[test]
    fn grand_total_sums_every_key_and_saturates() {
        let mut engine = RateEngine::new();
        engine.record(1, Direction::Up, 300);
        engine.record(2, Direction::Up, 100);
        engine.record(2, Direction::Down, 7);

        assert_eq!(engine.grand_total(), Counter { up: 400, down: 7 });

        engine.record(3, Direction::Down, u64::MAX);
        assert_eq!(engine.grand_total().down, u64::MAX);
    }

    #[test]
    fn zero_elapsed_keeps_pending_bytes() {
        let mut engine = RateEngine::new();
        engine.record(1, Direction::Up, 100);

        assert!(engine.tick(Duration::ZERO).is_empty());
        assert_eq!(rate_of(&engine.tick(Duration::from_secs(1)), 1).up_bps, 100);
    }

    #[test]
    fn counters_saturate_instead_of_overflowing() {
        let mut c = Counter {
            up: u64::MAX - 1,
            down: 0,
        };
        c.add(Direction::Up, 10);
        assert_eq!(c.up, u64::MAX);
    }
}
