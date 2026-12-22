use std::fmt;
use std::time::{Duration, Instant};

/// Failure when Android input capture recovery exhausts its retry budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputRecoveryError {
    Exhausted { last_error: String },
}

impl fmt::Display for InputRecoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exhausted { last_error } => write!(f, "Android input recovery exhausted: {last_error}"),
        }
    }
}

impl std::error::Error for InputRecoveryError {}

/// A capture must deliver PCM for a second before it earns another retry
/// budget. Slow failures and briefly successful reopens cannot retry forever.
pub struct Recovery {
    remaining: u8,
    next: Option<Instant>,
    stable_since: Option<Instant>,
    error: String,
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
    pub fn failed(&mut self, error: impl fmt::Display, now: Instant) {
        self.error = error.to_string();
        self.stable_since = None;
        self.next = Some(now + Duration::from_millis(100));
    }

    pub fn attempt(&mut self, now: Instant) -> Result<bool, InputRecoveryError> {
        if self.remaining == 0 {
            return Err(InputRecoveryError::Exhausted {
                last_error: self.error.clone(),
            });
        }
        if self.next.is_some_and(|next| now < next) {
            return Ok(false);
        }
        self.remaining -= 1;
        Ok(true)
    }

    pub fn captured(&mut self, now: Instant) {
        let since = self.stable_since.get_or_insert(now);
        if now.duration_since(*since) >= Duration::from_secs(1) {
            self.remaining = 3;
            self.next = None;
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/android_recovery.rs"]
pub(crate) mod tests;
