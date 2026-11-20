use std::time::{Duration, Instant};
test_access! {

/// A capture must deliver PCM for a second before it earns another retry
/// budget. Slow failures and briefly successful reopens cannot retry forever.
pub(super) struct Recovery {
    remaining: u8,
    next: Option<Instant>,
    stable_since: Option<Instant>,
    error: String,
}
}

impl Default for Recovery {
    fn default() -> Self {
        Self {
            remaining: 3,
            next: None,
            stable_since: None,
            error: String::new(),
        }
    }
}

impl Recovery {
    test_access! {
        pub(super) fn failed(&mut self, error: String, now: Instant) {
            self.error = error;
            self.stable_since = None;
            self.next = Some(now + Duration::from_millis(100));
        }
    }

    test_access! {

        pub(super) fn attempt(&mut self, now: Instant) -> Result<bool, String> {
            if self.remaining == 0 {
                return Err(format!("Android input recovery exhausted: {}", self.error));
            }
            if self.next.is_some_and(|next| now < next) {
                return Ok(false);
            }
            self.remaining -= 1;
            Ok(true)
        }
    }

    test_access! {

        pub(super) fn captured(&mut self, now: Instant) {
            let since = self.stable_since.get_or_insert(now);
            if now.duration_since(*since) >= Duration::from_secs(1) {
                self.remaining = 3;
                self.next = None;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/android_recovery.rs"]
pub(crate) mod tests;
