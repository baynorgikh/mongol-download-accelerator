//! Token bucket хурдны хязгаарлагч. Бүх таталт, бүх холболт нэг bucket хуваалцана.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct RateLimiter {
    /// byte/сек, 0 = хязгааргүй
    rate: AtomicU64,
    state: Mutex<(f64, Instant)>,
}

impl RateLimiter {
    pub fn new(rate_bps: u64) -> Self {
        RateLimiter {
            rate: AtomicU64::new(rate_bps),
            state: Mutex::new((0.0, Instant::now())),
        }
    }

    pub fn set_rate(&self, rate_bps: u64) {
        self.rate.store(rate_bps, Ordering::Relaxed);
    }

    pub fn rate(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }

    /// `n` byte илгээхийн өмнө дуудна. Хязгаар байвал шаардлагатай хугацаагаар хүлээнэ.
    pub async fn acquire(&self, n: usize) {
        loop {
            let rate = self.rate();
            if rate == 0 {
                return;
            }
            let wait = {
                let mut st = self.state.lock().unwrap();
                let now = Instant::now();
                let elapsed = now.duration_since(st.1).as_secs_f64();
                // Bucket-ийн багтаамж: 0.25 секундын урсгал (burst хязгаарлана)
                let cap = (rate as f64 * 0.25).max(n as f64);
                st.0 = (st.0 + elapsed * rate as f64).min(cap);
                st.1 = now;
                if st.0 >= n as f64 {
                    st.0 -= n as f64;
                    None
                } else {
                    let deficit = n as f64 - st.0;
                    Some(Duration::from_secs_f64(deficit / rate as f64))
                }
            };
            match wait {
                None => return,
                Some(d) => tokio::time::sleep(d.min(Duration::from_millis(250))).await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn limits_rate() {
        let l = RateLimiter::new(1_000_000);
        let t = Instant::now();
        for _ in 0..20 {
            l.acquire(100_000).await; // нийт 2 MB @ 1 MB/s
        }
        let el = t.elapsed().as_secs_f64();
        assert!(el > 1.5 && el < 2.6, "elapsed {el}");
    }
    #[tokio::test]
    async fn unlimited() {
        let l = RateLimiter::new(0);
        let t = Instant::now();
        l.acquire(1 << 30).await;
        assert!(t.elapsed() < Duration::from_millis(10));
    }
}
