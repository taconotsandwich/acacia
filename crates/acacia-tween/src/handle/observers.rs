use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};

use acacia_ecs::world::World;

use super::{PlaybackLease, TweenResult, TweenSnapshot};
use crate::clip::NativeCallback;

type TerminatedCallback = Arc<dyn Fn(&mut World, TweenResult) + Send + Sync>;

#[derive(Default)]
pub(crate) struct Observers {
    pub complete_reservation: Option<crate::capacity::CallbackReservation>,
    pub terminated_reservation: Option<crate::capacity::CallbackReservation>,
    pub managed_reservations: [Option<crate::capacity::CallbackReservation>; 2],
    pub complete: Option<NativeCallback>,
    pub terminated: Option<TerminatedCallback>,
    pub delivered: bool,
    pub waiters: Vec<(u64, Waker)>,
    pub next_waiter: u64,
    pub(super) cancellations: hashbrown::HashMap<usize, super::cancellation::Subscription>,
    pub(super) retirement: Option<Box<dyn FnOnce(TweenSnapshot) + Send>>,
    pub failures: Vec<Box<dyn core::any::Any + Send>>,
}

/// Resolves on retirement, independently of callback dispatch.
pub struct TweenWait {
    pub(super) lease: Arc<PlaybackLease>,
    pub(super) id: u64,
}

impl Future for TweenWait {
    type Output = TweenResult;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        // Registration and retirement both acquire observers before the snapshot,
        // so a waiter cannot miss retirement's transfer of wake ownership.
        let mut observers = this
            .lease
            .observers
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(result) = this.lease.snapshot().result {
            drop(observers);
            return Poll::Ready(result);
        }
        if let Some((_, waker)) = observers.waiters.iter_mut().find(|(id, _)| *id == this.id) {
            if !waker.will_wake(cx.waker()) {
                *waker = cx.waker().clone();
            }
        } else {
            observers.waiters.push((this.id, cx.waker().clone()));
        }
        Poll::Pending
    }
}

impl Drop for TweenWait {
    fn drop(&mut self) {
        let waiter = {
            let mut observers = self
                .lease
                .observers
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            observers
                .waiters
                .iter()
                .position(|(id, _)| *id == self.id)
                .map(|index| observers.waiters.swap_remove(index))
        };
        // Release the executor's waker after unlocking the lease.
        drop(waiter);
    }
}
