//! Minimum-interval rate limiter shared across threads.
//!
//! Every outbound HTTP call (deals, transit, schools …) passes through one
//! limiter so parallel tool sections never burst more than `1 / min_interval`
//! requests per second to the public APIs.

use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct RateLimiter {
    min_interval: Duration,
    next_allowed: Mutex<Instant>,
}

impl RateLimiter {
    pub fn new(min_interval: Duration) -> Self {
        RateLimiter {
            min_interval,
            next_allowed: Mutex::new(Instant::now()),
        }
    }

    pub fn min_interval(&self) -> Duration {
        self.min_interval
    }

    /// Block until a request slot is available, then reserve it.
    pub fn acquire(&self) {
        let mut guard = match self.next_allowed.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        let now = Instant::now();
        let slot = if *guard > now { *guard } else { now };
        let wait = slot.duration_since(now);
        *guard = slot + self.min_interval;
        drop(guard);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_calls_by_min_interval() {
        let limiter = RateLimiter::new(Duration::from_millis(40));
        let start = Instant::now();
        limiter.acquire();
        limiter.acquire();
        limiter.acquire();
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(75), "elapsed: {elapsed:?}");
        assert_eq!(limiter.min_interval(), Duration::from_millis(40));
    }

    #[test]
    fn zero_interval_does_not_block() {
        let limiter = RateLimiter::new(Duration::ZERO);
        let start = Instant::now();
        for _ in 0..100 {
            limiter.acquire();
        }
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}
