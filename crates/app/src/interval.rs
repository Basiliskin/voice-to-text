use std::{
    cell::Cell,
    time::{Duration, Instant},
};

/// Lets work through at most once per period.
pub struct Interval {
    period: Duration,
    last: Cell<Option<Instant>>,
}

impl Interval {
    pub fn new(period: Duration) -> Self {
        Self { period, last: Cell::default() }
    }

    /// `true` starts the next period.
    pub fn is_due(&self) -> bool {
        let due = self.last.get().is_none_or(|last| last.elapsed() >= self.period);
        if due {
            self.last.set(Some(Instant::now()));
        }
        due
    }

    /// Makes it due at once.
    pub fn reset(&self) {
        self.last.set(None);
    }
}
