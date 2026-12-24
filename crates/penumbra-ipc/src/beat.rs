//! The rate limit of the `Beat` signal.

use std::time::{Duration, Instant};

/// Limits `Beat` signals to at most 8 per second.
#[derive(Debug, Clone, Default)]
pub struct BeatThrottle {
    last: Option<Instant>,
}

impl BeatThrottle {
    /// The shortest time between two `Beat` signals.
    pub const MIN_INTERVAL: Duration = Duration::from_millis(125);

    /// Makes a throttle that allows the next beat.
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Returns `true` when a beat at `now` may emit a signal and records it.
    pub fn allow(&mut self, now: Instant) -> bool {
        let ready = self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= Self::MIN_INTERVAL);
        if ready {
            self.last = Some(now);
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_at_most_eight_per_second() {
        let start = Instant::now();
        let mut throttle = BeatThrottle::new();
        let allowed = (0..100)
            .map(|i| start + Duration::from_millis(i * 10))
            .filter(|&now| throttle.allow(now))
            .count();
        assert_eq!(allowed, 8);
    }

    #[test]
    fn allows_again_after_the_interval() {
        let start = Instant::now();
        let mut throttle = BeatThrottle::new();
        assert!(throttle.allow(start));
        assert!(!throttle.allow(start + Duration::from_millis(124)));
        assert!(throttle.allow(start + BeatThrottle::MIN_INTERVAL));
    }
}
