use std::time::{Duration, Instant};
use voice_to_text_core::Clock;

pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for SystemClock {
    fn today(&self) -> jiff::ZonedDateTime {
        jiff::ZonedDateTime::now()
    }

    /// On macOS `Instant` stands still while the Mac sleeps.
    fn elapsed(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
