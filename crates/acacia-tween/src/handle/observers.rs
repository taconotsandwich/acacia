use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_ecs::world::World;

use super::{PlaybackLease, TweenResult};
use crate::clip::NativeCallback;

type TerminatedCallback = Arc<dyn Fn(&mut World, TweenResult) + Send + Sync>;

#[derive(Default)]
pub(crate) struct Observers {
    pub complete: Option<NativeCallback>,
    pub terminated: Option<TerminatedCallback>,
    pub delivered: bool,
    pub waiters: Vec<Waker>,
}

/// Resolves on retirement, independently of callback dispatch.
pub struct TweenWait {
    pub(super) lease: Arc<PlaybackLease>,
}

impl Future for TweenWait {
    type Output = TweenResult;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // Serialize registration with retirement's wake pass, then check the
        // snapshot. Retirement releases its snapshot lock before taking this.
        let mut observers = self
            .lease
            .observers
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(result) = self.lease.snapshot().result {
            return Poll::Ready(result);
        }
        if !observers.waiters.iter().any(|w| w.will_wake(cx.waker())) {
            observers.waiters.push(cx.waker().clone());
        }
        Poll::Pending
    }
}
