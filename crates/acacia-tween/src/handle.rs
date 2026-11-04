use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

mod cancellation;
mod observers;
#[cfg(test)]
pub(crate) mod tests;
pub use cancellation::TweenCancellationToken;
pub(crate) use observers::Observers;
pub use observers::TweenWait;

use acacia_ecs::world::World;

use crate::{
    error::TweenError,
    id::{SlotId, TweenId},
    lifecycle::TweenOutcome,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenPlaybackState {
    Playing,
    Paused,
    Terminated,
    Pending,
    Delayed,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenResult {
    pub id: TweenId,
    pub outcome: TweenOutcome,
    pub elapsed: f64,
    pub completed_cycles: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenSnapshot {
    pub id: TweenId,
    pub state: TweenPlaybackState,
    pub elapsed: f64,
    pub duration: f64,
    pub progress: f64,
    pub cycle_progress: f64,
    pub is_reversing: bool,
    pub completed_cycles: u64,
    pub time_scale: f64,
    pub result: Option<TweenResult>,
}

impl TweenSnapshot {
    pub fn total_progress(&self) -> Option<f64> {
        self.duration.is_finite().then_some(self.progress)
    }
}

impl Default for TweenSnapshot {
    fn default() -> Self {
        Self {
            id: TweenId::INVALID,
            state: TweenPlaybackState::Terminated,
            elapsed: 0.,
            duration: 0.,
            progress: 0.,
            cycle_progress: 0.,
            is_reversing: false,
            completed_cycles: 0,
            time_scale: 1.,
            result: None,
        }
    }
}

pub(crate) struct PlaybackLease {
    pub session: u64,
    pub id: SlotId,
    snapshot: Mutex<TweenSnapshot>,
    pub observers: Mutex<Observers>,
    pub cancel_requested: AtomicBool,
    pub managed_observer: AtomicU64,
    pub callback_budget: Arc<crate::capacity::CallbackBudget>,
}

impl PlaybackLease {
    pub fn new(
        session: u64,
        id: SlotId,
        duration: f64,
        time_scale: f64,
        callback_budget: Arc<crate::capacity::CallbackBudget>,
    ) -> Self {
        Self {
            session,
            id,
            observers: Mutex::new(Observers::default()),
            cancel_requested: AtomicBool::new(false),
            managed_observer: AtomicU64::new(0),
            callback_budget,
            snapshot: Mutex::new(TweenSnapshot {
                id: TweenId::new(session, id),
                state: TweenPlaybackState::Pending,
                elapsed: 0.0,
                duration,
                progress: 0.0,
                cycle_progress: 0.0,
                is_reversing: false,
                completed_cycles: 0,
                time_scale,
                result: None,
            }),
        }
    }

    pub(crate) fn identity(&self) -> TweenId {
        TweenId::new(self.session, self.id)
    }

    pub(crate) fn publish_id(&mut self, id: SlotId) {
        self.id = id;
        let identity = self.identity();
        self.snapshot
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .id = identity;
    }

    pub fn snapshot(&self) -> TweenSnapshot {
        *self
            .snapshot
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn store(&self, value: TweenSnapshot) {
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        // A world-independent retirement may have won after the caller read
        // its snapshot. Terminal state and metadata belong to that winner.
        if snapshot.result.is_none() {
            *snapshot = value;
        }
    }

    pub fn terminate(&self, outcome: TweenOutcome) -> TweenResult {
        // Use the same lock order as waiter registration. Publishing the result
        // and taking its wake/cleanup ownership must be atomic to observer teardown.
        let mut observers = self.observers.lock().unwrap_or_else(|p| p.into_inner());
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(result) = snapshot.result {
            return result;
        }
        let result = TweenResult {
            id: snapshot.id,
            outcome,
            elapsed: snapshot.elapsed,
            completed_cycles: snapshot.completed_cycles,
        };
        snapshot.state = TweenPlaybackState::Terminated;
        snapshot.result = Some(result);
        if outcome == TweenOutcome::Completed {
            snapshot.progress = 1.0;
        }
        let retired = *snapshot;
        let waiters = core::mem::take(&mut observers.waiters);
        let cancellations = core::mem::take(&mut observers.cancellations);
        let retirement = observers.retirement.take();
        drop(snapshot);
        drop(observers);
        drop(cancellations);
        if let Some(notify) = retirement {
            if let Err(error) =
                std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| notify(retired)))
            {
                self.observers
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .failures
                    .push(error);
            }
        }
        for (_, waiter) in waiters {
            if let Err(error) =
                std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| waiter.wake()))
            {
                self.observers
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .failures
                    .push(error);
            }
        }
        result
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn observe_retirement(&self, notify: Box<dyn FnOnce(TweenSnapshot) + Send>) -> bool {
        let mut observers = self.observers.lock().unwrap_or_else(|p| p.into_inner());
        let snapshot = self.snapshot();
        if snapshot.result.is_none() {
            if observers.retirement.is_some() {
                return false;
            }
            observers.retirement = Some(notify);
        } else {
            drop(observers);
            notify(snapshot);
        }
        true
    }

    pub(crate) fn abandon_observers(&self) {
        let abandoned = {
            let mut observers = self.observers.lock().unwrap_or_else(|p| p.into_inner());
            core::mem::replace(
                &mut *observers,
                Observers {
                    delivered: true,
                    ..Default::default()
                },
            )
        };
        // Captured values and cancellation registrations can run destructors.
        // Release them after unlocking the observer state.
        drop(abandoned);
    }
}

/// One playback, retaining its terminal snapshot after the native slot is reused.
#[derive(Clone, Default)]
pub struct TweenHandle {
    pub(crate) lease: Option<Arc<PlaybackLease>>,
}

impl TweenHandle {
    pub fn id(&self) -> TweenId {
        self.lease
            .as_ref()
            .map_or(TweenId::INVALID, |lease| lease.identity())
    }

    pub fn request_cancel(&self) {
        if let Some(lease) = &self.lease {
            lease.cancel_requested.store(true, Ordering::Release);
        }
    }

    pub fn wait_async(
        &self,
        _world: &mut World,
        cancellation: Option<&TweenCancellationToken>,
    ) -> Result<TweenWait, TweenError> {
        let lease = self.lease.clone().ok_or(TweenError::InvalidHandle)?;
        let id = {
            let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
            observers.next_waiter = observers
                .next_waiter
                .checked_add(1)
                .ok_or(TweenError::CapacityExceeded)?;
            // Tokens belong to playback, including after a particular future
            // is dropped. One subscription per token avoids accumulating work
            // when callers repeatedly obtain a wait for the same playback.
            if lease.snapshot().result.is_none() {
                if let Some(token) = cancellation {
                    if let hashbrown::hash_map::Entry::Vacant(entry) =
                        observers.cancellations.entry(token.identity())
                    {
                        if let Some(subscription) = token.register(&lease)? {
                            entry.insert(subscription);
                        }
                    }
                }
            }
            observers.next_waiter
        };
        Ok(TweenWait { lease, id })
    }

    pub fn on_complete(
        &self,
        _world: &mut World,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&Self, TweenError> {
        let lease = self.lease.as_ref().ok_or(TweenError::InvalidHandle)?;
        let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
        if !observers.delivered {
            if observers.complete.is_none() {
                observers.complete_reservation = Some(lease.callback_budget.reserve(1)?);
            }
            let old = observers.complete.replace(Arc::new(callback));
            drop(observers);
            drop(old);
        }
        Ok(self)
    }

    pub fn on_terminated(
        &self,
        _world: &mut World,
        callback: impl Fn(&mut World, TweenResult) + Send + Sync + 'static,
    ) -> Result<&Self, TweenError> {
        let lease = self.lease.as_ref().ok_or(TweenError::InvalidHandle)?;
        let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
        if !observers.delivered {
            if observers.terminated.is_none() {
                observers.terminated_reservation = Some(lease.callback_budget.reserve(1)?);
            }
            let old = observers.terminated.replace(Arc::new(callback));
            drop(observers);
            drop(old);
        }
        Ok(self)
    }

    pub fn is_active(&self, _world: &World) -> bool {
        self.lease
            .as_ref()
            .is_some_and(|lease| lease.snapshot().result.is_none())
    }

    pub fn get_snapshot(&self, _world: &World) -> Option<TweenSnapshot> {
        self.lease.as_ref().map(|lease| lease.snapshot())
    }

    pub fn pause(&self, world: &mut World) -> Result<(), TweenError> {
        crate::runtime::control(world, self, crate::runtime::Control::Pause)
    }

    pub fn resume(&self, world: &mut World) -> Result<(), TweenError> {
        crate::runtime::control(world, self, crate::runtime::Control::Resume)
    }

    pub fn kill(&self, world: &mut World) -> Result<(), TweenError> {
        crate::runtime::control(
            world,
            self,
            crate::runtime::Control::Terminate(TweenOutcome::Killed),
        )
    }

    pub fn cancel(&self, world: &mut World) -> Result<(), TweenError> {
        crate::runtime::control(
            world,
            self,
            crate::runtime::Control::Terminate(TweenOutcome::Canceled),
        )
    }

    pub fn complete(&self, world: &mut World) -> Result<(), TweenError> {
        crate::runtime::control(world, self, crate::runtime::Control::Complete)
    }

    pub fn seek(&self, world: &mut World, seconds: f64) -> Result<(), TweenError> {
        crate::error::validate_time(seconds)?;
        crate::runtime::control(world, self, crate::runtime::Control::Seek(seconds))
    }

    pub fn set_progress(&self, world: &mut World, progress: f64) -> Result<(), TweenError> {
        if !progress.is_finite() || !(0.0..=1.0).contains(&progress) {
            return Err(TweenError::InvalidTime);
        }
        let duration = self
            .get_snapshot(world)
            .ok_or(TweenError::InvalidHandle)?
            .duration;
        if !duration.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        self.seek(world, duration * progress)
    }

    pub fn set_time_scale(&self, world: &mut World, time_scale: f32) -> Result<(), TweenError> {
        let time_scale = f64::from(time_scale);
        crate::error::validate_time(time_scale)?;
        crate::runtime::control(world, self, crate::runtime::Control::TimeScale(time_scale))
    }
}

impl core::fmt::Debug for TweenHandle {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TweenHandle")
            .field("id", &self.id())
            .finish()
    }
}

impl PartialEq for TweenHandle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.lease, &other.lease) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl Eq for TweenHandle {}
