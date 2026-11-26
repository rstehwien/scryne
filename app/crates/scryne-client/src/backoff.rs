//! Reconnect delays: jittered 1, 2, 4, 8, 16, then at most 30 seconds,
//! reset after 30 seconds of a healthy connection.

/// The delay ceilings, in milliseconds.
pub const DELAYS_MS: [u64; 6] = [1_000, 2_000, 4_000, 8_000, 16_000, 30_000];
/// How long a connection must stay ready to reset the delays.
pub const HEALTHY_MS: u64 = 30_000;

#[derive(Clone, Debug, Default)]
pub struct Backoff {
    attempt: usize,
    ready_since: Option<u64>,
}

impl Backoff {
    /// The connection became ready at `now`.
    pub fn ready(&mut self, now: u64) {
        self.ready_since = Some(now);
    }

    /// The connection failed or was lost at `now`; returns how long to wait
    /// before the next attempt. `random` is any value from the host's
    /// random source, spreading delays between half and all of the ceiling.
    pub fn failed(&mut self, now: u64, random: u32) -> u64 {
        if self.ready_since.take().is_some_and(|since| now.saturating_sub(since) >= HEALTHY_MS) {
            self.attempt = 0;
        }
        let ceiling = DELAYS_MS[self.attempt.min(DELAYS_MS.len() - 1)];
        self.attempt += 1;
        ceiling / 2 + u64::from(random) % (ceiling / 2 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_cap_and_reset_after_a_healthy_spell() {
        let mut backoff = Backoff::default();
        let delays: Vec<u64> = (0..8).map(|_| backoff.failed(0, u32::MAX)).collect();
        let ceilings = [1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000, 30_000];
        for (delay, ceiling) in delays.iter().zip(ceilings) {
            assert!((ceiling / 2..=ceiling).contains(delay), "{delay} for {ceiling}");
        }
        backoff.ready(100);
        assert!(backoff.failed(100 + HEALTHY_MS - 1, 0) >= 15_000, "a short spell keeps the delay");
        backoff.ready(200_000);
        assert_eq!(backoff.failed(200_000 + HEALTHY_MS, 0), 500, "a healthy spell resets it");
    }
}
