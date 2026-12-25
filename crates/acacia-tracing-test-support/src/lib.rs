//! Subscribers for the tests that read what the code under test logs.

#![forbid(unsafe_code)]

use std::sync::OnceLock;

use tracing::subscriber::{DefaultGuard, NoSubscriber};
use tracing::{Dispatch, Subscriber};

/// A second subscriber beside the one a test sets. While a process has only
/// one, `tracing` asks the thread that first reaches an event whether anyone
/// wants it and keeps the answer for all threads. In a test binary that can be
/// the thread of a test that captures nothing, and the test that does capture
/// then never sees the event. Beside a second subscriber `tracing` asks every
/// one, and each thread's own decides at each event. This one is no thread's
/// default and no global one, so no event reaches it.
static IDLE_SUBSCRIBER: OnceLock<Dispatch> = OnceLock::new();

/// Runs `action` with `subscriber` as this thread's own.
pub fn with_subscriber<T>(subscriber: impl Subscriber + Send + Sync, action: impl FnOnce() -> T) -> T {
    let _guard = set_subscriber(subscriber);
    action()
}

/// Makes `subscriber` this thread's own until the guard is dropped.
#[must_use = "dropping the guard unsets the subscriber"]
pub fn set_subscriber(subscriber: impl Subscriber + Send + Sync) -> DefaultGuard {
    IDLE_SUBSCRIBER.get_or_init(|| Dispatch::new(NoSubscriber::default()));
    tracing::dispatcher::set_default(&Dispatch::new(subscriber))
}

#[cfg(test)]
mod tests;
