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
mod tests {
    use super::*;
    use crate::{TweenClip, TweenOutcome, TweenPlugin};
    use std::{
        future::Future,
        pin::Pin,
        task::{Context, Poll, Waker},
    };

    #[test]
    fn repeated_abandoned_waits_share_playback_owned_subscriptions() {
        let mut world = acacia_ecs::World::new();
        let handle = TweenClip::delay(10.).unwrap().play(&mut world).unwrap();
        let token = TweenCancellationToken::new();
        let same_token = token.clone();
        for _ in 0..4096 {
            drop(handle.wait_async(&mut world, Some(&token)).unwrap());
            drop(handle.wait_async(&mut world, Some(&same_token)).unwrap());
        }
        assert_eq!(token.0.lock().unwrap().playbacks.len(), 1);
        assert_eq!(Arc::strong_count(&token.0), 3); // two callers, one subscription
        let second = TweenCancellationToken::new();
        drop(handle.wait_async(&mut world, Some(&second)).unwrap());
        second.cancel();
        TweenPlugin::advance_manual(&mut world, 0.).unwrap();
        assert_eq!(
            handle.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::Canceled
        );
        assert!(token.0.lock().unwrap().playbacks.is_empty());
        assert_eq!(Arc::strong_count(&token.0), 2);
        assert_eq!(Arc::strong_count(&second.0), 1);
    }

    #[test]
    fn shared_token_entries_release_independently_on_retirement_and_world_drop() {
        let mut world = acacia_ecs::World::new();
        let token = TweenCancellationToken::new();
        let mut handles: Vec<_> = (0..512)
            .map(|_| {
                let handle = TweenClip::delay(10.).unwrap().play(&mut world).unwrap();
                let wait = handle.wait_async(&mut world, Some(&token)).unwrap();
                (handle, wait)
            })
            .collect();
        for index in (0..handles.len()).step_by(2).rev() {
            handles[index].0.complete(&mut world).unwrap();
        }
        assert_eq!(token.0.lock().unwrap().playbacks.len(), 256);
        drop(world);
        assert!(token.0.lock().unwrap().playbacks.is_empty());
        assert_eq!(Arc::strong_count(&token.0), 1);
        token.cancel();
        for (index, (_, wait)) in handles.iter_mut().enumerate() {
            let Poll::Ready(result) = Pin::new(wait).poll(&mut Context::from_waker(Waker::noop()))
            else {
                panic!("world destruction settles every wait");
            };
            assert_eq!(
                result.outcome,
                if index % 2 == 0 {
                    TweenOutcome::Completed
                } else {
                    TweenOutcome::SessionReset
                }
            );
        }
    }
}
