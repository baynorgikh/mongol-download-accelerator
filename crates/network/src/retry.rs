//! Exponential backoff + jitter.

use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Backoff {
    pub base: Duration,
    pub max: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Backoff {
            base: Duration::from_millis(500),
            max: Duration::from_secs(30),
        }
    }
}

impl Backoff {
    /// `attempt` (0-ээс) дахь хүлээх хугацаа: base * 2^attempt, "full jitter"-ийн хагас
    /// (0.5x–1.0x). Retry-After өгөгдвөл түүнээс багагүй хүлээнэ.
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let exp = self
            .base
            .saturating_mul(1u32.checked_shl(attempt.min(20)).unwrap_or(u32::MAX));
        let capped = exp.min(self.max);
        let jitter = 0.5 + 0.5 * pseudo_random();
        let d = capped.mul_f64(jitter);
        match retry_after {
            Some(ra) if ra > d => ra,
            _ => d,
        }
    }
}

/// Энгийн xorshift — crypto биш, зөвхөн jitter-т зориулав.
fn pseudo_random() -> f64 {
    use std::cell::Cell;
    use std::time::{SystemTime, UNIX_EPOCH};
    thread_local! {
        static STATE: Cell<u64> = Cell::new(
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x9E3779B97F4A7C15) | 1
        );
    }
    STATE.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grows_and_caps() {
        let b = Backoff::default();
        let d0 = b.delay(0, None);
        assert!(d0 >= Duration::from_millis(250) && d0 <= Duration::from_millis(500));
        let d3 = b.delay(3, None);
        assert!(d3 >= Duration::from_secs(2) && d3 <= Duration::from_secs(4));
        assert!(b.delay(30, None) <= Duration::from_secs(30));
        assert_eq!(
            b.delay(0, Some(Duration::from_secs(7))),
            Duration::from_secs(7)
        );
    }
}
