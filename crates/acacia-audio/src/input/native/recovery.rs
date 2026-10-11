use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Retry {
    next: Option<Instant>,
    attempts: u8,
}

impl Retry {
    pub(super) fn waiting(&self, now: Instant) -> Option<Instant> {
        self.next.filter(|next| *next > now)
    }

    pub(super) fn failed(&mut self, now: Instant) -> Instant {
        // Invalidated streams can outlive a server restart or route change.
        // Keep recovering until stopped; terminal device errors are handled
        // separately by the input owner. Bound the retry rate, not the outage.
        let delay = Duration::from_millis((250u64 << self.attempts.min(5)).min(5_000));
        let next = now + delay;
        self.next = Some(next);
        self.attempts = self.attempts.saturating_add(1);
        next
    }
}

#[cfg(test)]
#[path = "../../tests/input/native_recovery.rs"]
mod tests;
