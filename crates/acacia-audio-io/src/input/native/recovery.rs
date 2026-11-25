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
    test_access! {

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
}
test_access! {

// A capture's processing preference can change the iOS route asynchronously.
// Keep its lease while retrying the discarded stream with a freshly selected
// device format. Never retry ordinary failures or override an interruption.
#[cfg(any(target_os = "ios", any(test, feature = "test-support")))]
pub(super) fn open_route_stable<T>(
    session: &crate::session::Session,
    mut open: impl FnMut() -> Result<T, acacia_audio_core::AudioError>,
) -> Result<T, acacia_audio_core::AudioError> {
    for attempt in 0..3 {
        let epoch = session.device_epoch();
        let result = open();
        if attempt == 2
            || !matches!(&result, Err(acacia_audio_core::AudioError::Device(_)))
            || session.suspended()
            || session.device_epoch() == epoch
        {
            return result;
        }
    }
    unreachable!()
}
}

#[cfg(test)]
#[path = "../../tests/input/native_recovery.rs"]
pub(crate) mod tests;
