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

    pub(super) fn failed(&mut self, now: Instant) -> Option<Instant> {
        // Allow a peer's owner to retire the shared driver without blocking
        // either owner thread. Permanent device failures still terminate.
        self.next = (self.attempts < 3).then(|| now + Duration::from_millis(250 << self.attempts));
        self.attempts = self.attempts.saturating_add(1);
        self.next
    }
}

#[cfg(test)]
#[path = "../../tests/input/native_recovery.rs"]
mod tests;
