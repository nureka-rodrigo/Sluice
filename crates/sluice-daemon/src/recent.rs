//! The last few minutes of total traffic in fine buckets, kept in memory.
//!
//! The history stores whole minutes, which makes a five-minute graph five
//! steps. This ring keeps the daemon's total download and upload in
//! [`BUCKET_SECS`]-second buckets for [`RECENT_SECS`] seconds so a short graph
//! can be smooth. It holds totals only (no app, host or type) and costs a few
//! kilobytes. The history saves a copy now and then (see [`RecentRing::save`])
//! and a restarted service loads it back ([`RecentRing::restore`]), so a
//! restart does not empty the live chart. The seconds the service was down
//! read as quiet buckets.

use std::collections::BTreeMap;

use sluice_core::Direction;
use sluice_ipc::{HistoryBucket, RecentReply};
use sluice_store::SavedRecent;

/// Length of one bucket, in seconds.
pub const BUCKET_SECS: i64 = 5;

/// How far back the ring reaches, in seconds. A bit over five minutes, so a
/// five-minute graph always has its first bucket whole.
pub const RECENT_SECS: i64 = 360;

/// More buckets than the window holds means the clock jumped about: start over
/// rather than grow.
const MAX_SLOTS: usize = (RECENT_SECS / BUCKET_SECS) as usize * 4;

#[derive(Debug, Default)]
pub struct RecentRing {
    /// Bucket start (unix seconds) -> (up, down). Only buckets with bytes.
    slots: BTreeMap<i64, (u64, u64)>,
    /// When the ring began to count, in unix seconds. Earlier buckets are
    /// unknown, not quiet.
    began: Option<i64>,
}

fn bucket_start(secs: i64) -> i64 {
    secs.div_euclid(BUCKET_SECS) * BUCKET_SECS
}

impl RecentRing {
    /// Note the time and drop what has aged out. Call once per tick.
    pub fn advance(&mut self, now_ms: u64) {
        let now = i64::try_from(now_ms / 1000).unwrap_or(0);
        self.began.get_or_insert(now);
        let oldest = bucket_start(now) - RECENT_SECS;
        self.slots = self.slots.split_off(&oldest);
        if self.slots.len() > MAX_SLOTS {
            self.slots.clear();
        }
    }

    /// Add `bytes` moved at `now_ms`.
    pub fn record(&mut self, now_ms: u64, direction: Direction, bytes: u64) {
        let start = bucket_start(i64::try_from(now_ms / 1000).unwrap_or(0));
        let slot = self.slots.entry(start).or_default();
        let part = match direction {
            Direction::Up => &mut slot.0,
            Direction::Down => &mut slot.1,
        };
        *part = part.saturating_add(bytes);
    }

    /// A copy to keep across a restart, or `None` before the ring has begun.
    pub fn save(&self, now_ms: u64) -> Option<SavedRecent> {
        let saved = i64::try_from(now_ms / 1000).unwrap_or(0);
        Some(SavedRecent {
            began: self.began?,
            saved,
            buckets: self
                .slots
                .iter()
                .map(|(&start, &(up, down))| {
                    (
                        start,
                        i64::try_from(up).unwrap_or(i64::MAX),
                        i64::try_from(down).unwrap_or(i64::MAX),
                    )
                })
                .collect(),
        })
    }

    /// Take back a saved copy. Does nothing once it is [`RECENT_SECS`] or
    /// more old (the chart would be quiet buckets only), or if the ring has
    /// already begun. Buckets that aged out meanwhile are dropped.
    pub fn restore(&mut self, saved: &SavedRecent, now_ms: u64) {
        let now = i64::try_from(now_ms / 1000).unwrap_or(0);
        if self.began.is_some() || now.saturating_sub(saved.saved) >= RECENT_SECS {
            return;
        }
        let oldest = bucket_start(now) - RECENT_SECS;
        self.slots = saved
            .buckets
            .iter()
            .filter(|(start, _, _)| *start >= oldest)
            .take(MAX_SLOTS)
            .map(|&(start, up, down)| {
                (
                    start,
                    (
                        u64::try_from(up).unwrap_or(0),
                        u64::try_from(down).unwrap_or(0),
                    ),
                )
            })
            .collect();
        // Never later than now: a clock set back must not hide the present.
        self.began = Some(saved.began.min(now));
    }

    /// Every bucket of the last [`RECENT_SECS`] seconds up to the one holding
    /// `now_ms`, quiet ones as zeros. Nothing before the ring began.
    pub fn reply(&self, now_ms: u64) -> RecentReply {
        let now = i64::try_from(now_ms / 1000).unwrap_or(0);
        let last = bucket_start(now);
        let first = last - RECENT_SECS + BUCKET_SECS;
        let from = self.began.unwrap_or(now);
        let buckets = (0..RECENT_SECS / BUCKET_SECS)
            .map(|i| first + i * BUCKET_SECS)
            // A bucket that ended before the ring began was not watched.
            .filter(|start| start + BUCKET_SECS > from)
            .map(|start| {
                let (up, down) = self.slots.get(&start).copied().unwrap_or_default();
                HistoryBucket {
                    start,
                    up: i64::try_from(up).unwrap_or(i64::MAX),
                    down: i64::try_from(down).unwrap_or(i64::MAX),
                }
            })
            .collect();
        RecentReply {
            bucket_secs: BUCKET_SECS,
            from,
            buckets,
            rates: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_800_000_000_000; // a multiple of 5 s

    fn ring() -> RecentRing {
        let mut r = RecentRing::default();
        r.advance(T0);
        r
    }

    #[test]
    fn bytes_land_in_their_five_second_bucket() {
        let mut r = ring();
        r.record(T0 + 1_000, Direction::Down, 100);
        r.record(T0 + 4_999, Direction::Up, 7);
        r.record(T0 + 5_000, Direction::Down, 1);

        let reply = r.reply(T0 + 6_000);

        let at = |s: i64| reply.buckets.iter().find(|b| b.start == s).unwrap();
        let t0 = (T0 / 1000) as i64;
        assert_eq!((at(t0).down, at(t0).up), (100, 7));
        assert_eq!((at(t0 + 5).down, at(t0 + 5).up), (1, 0));
        assert_eq!(reply.bucket_secs, 5);
    }

    #[test]
    fn the_reply_is_dense_and_ends_at_the_current_bucket() {
        let mut r = RecentRing::default();
        // The ring began long before, so nothing is cut off.
        r.advance(T0 - 1_000_000);
        r.advance(T0);
        let reply = r.reply(T0 + 2_000);

        assert_eq!(reply.buckets.len(), (RECENT_SECS / BUCKET_SECS) as usize);
        assert_eq!(reply.buckets.last().unwrap().start, (T0 / 1000) as i64);
        assert!(reply
            .buckets
            .windows(2)
            .all(|w| w[1].start - w[0].start == 5));
        assert!(reply.buckets.iter().all(|b| b.up == 0 && b.down == 0));
    }

    #[test]
    fn nothing_is_reported_from_before_the_ring_began() {
        let mut r = RecentRing::default();
        r.advance(T0 + 12_000); // began 12 s into the bucket at T0 + 10 s
        r.record(T0 + 12_500, Direction::Down, 9);

        let reply = r.reply(T0 + 20_000);

        assert_eq!(reply.from, (T0 / 1000) as i64 + 12);
        // The bucket holding the start is kept (it is partly watched); earlier ones are not.
        assert_eq!(
            reply.buckets.first().unwrap().start,
            (T0 / 1000) as i64 + 10
        );
        assert_eq!(reply.buckets.iter().map(|b| b.down).sum::<i64>(), 9);
    }

    fn saved_at(r: &RecentRing, ms: u64) -> SavedRecent {
        r.save(ms).expect("the ring has begun")
    }

    #[test]
    fn a_restart_keeps_the_history_and_the_gap_reads_as_quiet() {
        let mut before = RecentRing::default();
        before.advance(T0 - 100_000);
        before.record(T0, Direction::Down, 40);
        before.record(T0 + 5_000, Direction::Up, 8);
        let saved = saved_at(&before, T0 + 6_000);

        // The service is back 20 s later.
        let back = T0 + 26_000;
        let mut after = RecentRing::default();
        after.restore(&saved, back);
        after.advance(back);
        after.record(back, Direction::Down, 2);
        let reply = after.reply(back);

        assert_eq!(reply.from, (T0 / 1000) as i64 - 100);
        let at = |s: i64| reply.buckets.iter().find(|b| b.start == s).unwrap();
        let t0 = (T0 / 1000) as i64;
        assert_eq!((at(t0).down, at(t0 + 5).up), (40, 8));
        // Nothing moved while it was down.
        assert_eq!((at(t0 + 10).down, at(t0 + 10).up), (0, 0));
        assert_eq!(at(t0 + 25).down, 2);
    }

    #[test]
    fn a_stale_copy_is_not_restored() {
        let mut before = ring();
        before.record(T0, Direction::Down, 40);
        let saved = saved_at(&before, T0 + 1_000);

        let mut after = RecentRing::default();
        after.restore(&saved, T0 + 1_000 + RECENT_SECS as u64 * 1000);

        assert!(after.slots.is_empty());
        assert!(after.began.is_none(), "the ring starts fresh");
    }

    #[test]
    fn restore_drops_buckets_that_aged_out_and_never_runs_twice() {
        let mut before = RecentRing::default();
        before.advance(T0 - 1_000_000);
        before.record(T0, Direction::Down, 1);
        before.record(T0 + 300_000, Direction::Down, 2);
        let saved = saved_at(&before, T0 + 301_000);

        let now = T0 + 380_000; // the first bucket is now past the window
        let mut after = RecentRing::default();
        after.restore(&saved, now);
        assert_eq!(after.slots.len(), 1);

        // A ring already counting keeps what it has.
        after.record(now, Direction::Down, 9);
        after.restore(&saved, now);
        assert_eq!(after.slots.len(), 2);
    }

    #[test]
    fn nothing_to_save_before_the_ring_begins() {
        assert!(RecentRing::default().save(T0).is_none());
    }

    #[test]
    fn old_buckets_age_out() {
        let mut r = ring();
        r.record(T0, Direction::Down, 5);
        r.advance(T0 + (RECENT_SECS as u64 + 10) * 1000);
        r.record(T0 + (RECENT_SECS as u64 + 10) * 1000, Direction::Down, 3);

        assert_eq!(r.slots.len(), 1, "the old bucket is gone");
        let reply = r.reply(T0 + (RECENT_SECS as u64 + 10) * 1000);
        assert_eq!(reply.buckets.iter().map(|b| b.down).sum::<i64>(), 3);
    }

    #[test]
    fn a_clock_that_jumps_cannot_grow_the_ring() {
        let mut r = ring();
        for i in 0..(MAX_SLOTS as u64 + 50) {
            r.record(T0 + i * 5_000, Direction::Down, 1);
        }
        r.advance(T0);
        assert!(r.slots.len() <= MAX_SLOTS);
    }

    #[test]
    fn byte_counts_saturate_instead_of_wrapping() {
        let mut r = ring();
        r.record(T0, Direction::Down, u64::MAX);
        r.record(T0, Direction::Down, 10);
        assert_eq!(r.reply(T0).buckets.last().unwrap().down, i64::MAX);
    }
}
