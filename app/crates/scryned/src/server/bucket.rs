//! Token buckets for request, control and authentication rates, in exact
//! integer units.

use tokio::time::Instant;

/// `per_window` tokens refill every `window_ms`, up to `burst` saved.
#[derive(Debug)]
pub struct Bucket {
    /// One token is `window_ms` units, so refill is `per_window` units a ms.
    units: u64,
    capacity: u64,
    refill: u64,
    window_ms: u64,
    last: Instant,
}

impl Bucket {
    pub fn new(per_window: u32, window_ms: u64, burst: u32, now: Instant) -> Self {
        let capacity = u64::from(burst) * window_ms;
        Self { units: capacity, capacity, refill: u64::from(per_window), window_ms, last: now }
    }

    fn fill(&mut self, now: Instant) {
        let elapsed = u64::try_from(now.saturating_duration_since(self.last).as_millis()).unwrap_or(u64::MAX);
        self.units = self.units.saturating_add(elapsed.saturating_mul(self.refill)).min(self.capacity);
        self.last = now;
    }

    /// Takes one token if one is there.
    pub fn take(&mut self, now: Instant) -> bool {
        self.fill(now);
        if self.units >= self.window_ms {
            self.units -= self.window_ms;
            true
        } else {
            false
        }
    }

    /// Whether a token is there, without taking it.
    pub fn ready(&mut self, now: Instant) -> bool {
        self.fill(now);
        self.units >= self.window_ms
    }

    /// Milliseconds until the next token.
    pub fn wait_ms(&self) -> u64 {
        if self.refill == 0 {
            u64::MAX
        } else {
            (self.window_ms - self.units.min(self.window_ms)).div_ceil(self.refill)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn burst_then_rate() {
        let start = Instant::now();
        let mut bucket = Bucket::new(60, 60_000, 10, start);
        assert_eq!((0..12).filter(|_| bucket.take(start)).count(), 10);
        assert_eq!(bucket.wait_ms(), 1000);
        assert!(!bucket.take(start + Duration::from_millis(999)));
        assert!(bucket.take(start + Duration::from_millis(1000)));
        let mut fast = Bucket::new(100, 1000, 200, start);
        assert_eq!((0..300).filter(|_| fast.take(start)).count(), 200);
        assert_eq!((0..300).filter(|_| fast.take(start + Duration::from_millis(100))).count(), 10);
    }
}
