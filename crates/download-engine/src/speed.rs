//! Бодит хурдыг хэмжих: сүүлийн хэдэн секундын цонх (current), идэвхтэй хугацааны дундаж (average).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub struct SpeedMeter {
    samples: VecDeque<(Instant, u64)>,
    window: Duration,
    session_start: Instant,
    session_start_bytes: u64,
    ema: f64,
}

impl SpeedMeter {
    pub fn new(start_bytes: u64) -> Self {
        let now = Instant::now();
        let mut samples = VecDeque::new();
        samples.push_back((now, start_bytes));
        SpeedMeter {
            samples,
            window: Duration::from_secs(2),
            session_start: now,
            session_start_bytes: start_bytes,
            ema: 0.0,
        }
    }

    /// Нийт татсан byte-ийг бүртгэнэ; (одоогийн хурд, дундаж хурд) буцаана (byte/сек).
    pub fn sample(&mut self, total_bytes: u64) -> (u64, u64) {
        let now = Instant::now();
        self.samples.push_back((now, total_bytes));
        while self.samples.len() > 2 {
            let (t, _) = self.samples[0];
            if now.duration_since(t) > self.window {
                self.samples.pop_front();
            } else {
                break;
            }
        }
        let (t0, b0) = self.samples[0];
        let dt = now.duration_since(t0).as_secs_f64();
        let inst = if dt > 0.05 {
            total_bytes.saturating_sub(b0) as f64 / dt
        } else {
            0.0
        };
        // ETA тогтвортой байхын тулд зөөлрүүлнэ
        self.ema = if self.ema == 0.0 { inst } else { self.ema * 0.7 + inst * 0.3 };
        let st = now.duration_since(self.session_start).as_secs_f64();
        let avg = if st > 0.05 {
            total_bytes.saturating_sub(self.session_start_bytes) as f64 / st
        } else {
            0.0
        };
        (inst as u64, avg as u64)
    }

    pub fn eta(&self, remaining: u64) -> Option<u64> {
        if self.ema < 1.0 {
            None
        } else {
            Some((remaining as f64 / self.ema).ceil() as u64)
        }
    }
}
