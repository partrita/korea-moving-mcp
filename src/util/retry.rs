//! Exponential backoff helpers used by the HTTP client and adapters.

use std::time::Duration;

/// Delay before retry number `attempt` (0-based): base, 2·base, 4·base … capped.
/// A small deterministic "jitter" (10–40 % of the delay, derived from `attempt`
/// and the provided `seed`) spreads retries without needing randomness.
pub fn backoff_delay(attempt: u32, base_ms: u64, max_ms: u64, seed: u64) -> Duration {
    let exp = 1u64.checked_shl(attempt.min(16)).unwrap_or(u64::MAX);
    let raw = base_ms.saturating_mul(exp).min(max_ms);
    let spread =
        raw / 10 + (raw * 3 / 10) * ((seed.wrapping_add(attempt as u64 * 7919)) % 100) / 100;
    Duration::from_millis(raw + spread)
}

/// HTTP status codes worth retrying.
pub fn is_retryable_status(status: u16) -> bool {
    status == 429 || status == 408 || (500..=599).contains(&status)
}

/// Decide the delay before the next attempt, or `None` when the attempt budget is spent.
pub fn next_retry(
    attempt: u32,
    max_retries: u32,
    base_ms: u64,
    max_ms: u64,
    seed: u64,
) -> Option<Duration> {
    if attempt >= max_retries {
        None
    } else {
        Some(backoff_delay(attempt, base_ms, max_ms, seed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_exponentially_and_caps() {
        let a = backoff_delay(0, 200, 5_000, 1).as_millis();
        let b = backoff_delay(1, 200, 5_000, 1).as_millis();
        let c = backoff_delay(2, 200, 5_000, 1).as_millis();
        assert!((200..=280).contains(&a), "a={a}");
        assert!((400..=560).contains(&b), "b={b}");
        assert!((800..=1120).contains(&c), "c={c}");
        let capped = backoff_delay(10, 200, 5_000, 1).as_millis();
        assert!((5_000..=7_000).contains(&capped), "capped={capped}");
    }

    #[test]
    fn retry_budget_is_enforced() {
        assert!(next_retry(0, 2, 10, 100, 3).is_some());
        assert!(next_retry(1, 2, 10, 100, 3).is_some());
        assert!(next_retry(2, 2, 10, 100, 3).is_none());
        assert!(next_retry(0, 0, 10, 100, 3).is_none());
    }

    #[test]
    fn retryable_statuses() {
        assert!(is_retryable_status(429));
        assert!(is_retryable_status(500));
        assert!(is_retryable_status(503));
        assert!(!is_retryable_status(400));
        assert!(!is_retryable_status(401));
        assert!(!is_retryable_status(404));
    }
}
