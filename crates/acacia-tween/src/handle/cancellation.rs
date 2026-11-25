use hashbrown::HashMap;
use std::sync::{Arc, Mutex, Weak, atomic::Ordering};

use super::PlaybackLease;
use crate::TweenError;

#[derive(Default)]
struct State {
    canceled: bool,
    next: u64,
    playbacks: HashMap<u64, Weak<PlaybackLease>>,
}

/// Thread-safe cancellation shared by any number of playback waits. Cancellation
/// requests are applied by the next native advance, including paused roots.
#[derive(Clone, Default)]
pub struct TweenCancellationToken(Arc<Mutex<State>>);

impl TweenCancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancellation_requested(&self) -> bool {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).canceled
    }

    pub(super) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub fn cancel(&self) {
        let playbacks = {
            let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
            state.canceled = true;
            core::mem::take(&mut state.playbacks)
        };
        for (_, playback) in playbacks {
            if let Some(lease) = playback.upgrade() {
                lease.cancel_requested.store(true, Ordering::Release);
            }
        }
    }

    pub(super) fn register(
        &self,
        lease: &Arc<PlaybackLease>,
    ) -> Result<Option<Subscription>, TweenError> {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.canceled {
            lease.cancel_requested.store(true, Ordering::Release);
            return Ok(None);
        }
        let id = state
            .next
            .checked_add(1)
            .ok_or(TweenError::CapacityExceeded)?;
        state.next = id;
        state.playbacks.insert(id, Arc::downgrade(lease));
        Ok(Some(Subscription {
            token: self.clone(),
            id,
        }))
    }
}

pub(super) struct Subscription {
    token: TweenCancellationToken,
    id: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let mut state = self.token.0.lock().unwrap_or_else(|p| p.into_inner());
        state.playbacks.remove(&self.id);
    }
}

#[cfg(test)]
#[path = "../tests/handle/cancellation.rs"]
mod tests;
