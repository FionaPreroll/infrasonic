// SPDX-License-Identifier: GPL-3.0-only
//! How a download tries again after the network failed (mobile links drop and come back): the
//! same rules in every player, also in the web player's audio worker. The caller brings the
//! clock, as the time since any fixed point, since the web player has no `Instant`.

use std::time::Duration;

/// How long a download keeps trying while no data arrives.
pub const GIVE_UP_AFTER: Duration = Duration::from_secs(120);
/// The wait before the first new try, doubled after each failed one up to [`MAX_RETRY`].
pub const FIRST_RETRY: Duration = Duration::from_millis(500);
pub const MAX_RETRY: Duration = Duration::from_secs(10);

/// The waits between the tries of one download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backoff {
    delay: Duration,
    since: Duration,
}

impl Backoff {
    /// A download that starts, or last made progress, at `now`.
    pub fn new(now: Duration) -> Self {
        Self {
            delay: FIRST_RETRY,
            since: now,
        }
    }

    /// Data arrived at `now`: the clock and the waits start over.
    pub fn progress(&mut self, now: Duration) {
        *self = Self::new(now);
    }

    /// The download was held on purpose until `now`: that time does not count.
    pub fn held(&mut self, now: Duration) {
        self.since = now;
    }

    /// A try failed at `now`: how long to wait before the next one, or `None` to give up.
    pub fn failed(&mut self, now: Duration) -> Option<Duration> {
        if now.saturating_sub(self.since) > GIVE_UP_AFTER {
            return None;
        }
        let wait = self.delay;
        self.delay = (self.delay * 2).min(MAX_RETRY);
        Some(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn waits_double_up_to_the_most() {
        let mut b = Backoff::new(s(0));
        let waits: Vec<_> = (0..7).map(|_| b.failed(s(1)).unwrap()).collect();
        let ms: Vec<_> = waits.iter().map(Duration::as_millis).collect();
        assert_eq!(ms, [500, 1000, 2000, 4000, 8000, 10_000, 10_000]);
    }

    #[test]
    fn gives_up_without_progress() {
        let mut b = Backoff::new(s(10));
        assert!(b.failed(s(10) + GIVE_UP_AFTER).is_some());
        assert_eq!(b.failed(s(11) + GIVE_UP_AFTER), None);
    }

    #[test]
    fn progress_starts_over_and_holding_does_not_count() {
        let mut b = Backoff::new(s(0));
        b.failed(s(1));
        b.failed(s(2));
        b.progress(s(100));
        assert_eq!(b.failed(s(101)), Some(FIRST_RETRY));
        assert!(b.failed(s(100) + GIVE_UP_AFTER).is_some());
        b.held(s(300));
        // the wait goes on doubling, the clock starts again
        assert_eq!(b.failed(s(301)), Some(FIRST_RETRY * 4));
        assert!(b.failed(s(300) + GIVE_UP_AFTER).is_some());
    }
}
