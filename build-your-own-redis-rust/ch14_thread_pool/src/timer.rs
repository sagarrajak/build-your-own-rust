//! Monotonic time for timers.
//!
//! Wall-clock time can jump forwards or backwards. Timer deadlines must use a
//! clock that only moves forward, so all deadlines are relative to one
//! `Instant` captured when the server starts.

use std::time::Instant;

pub struct Clock {
    start: Instant,
}

impl Clock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}
