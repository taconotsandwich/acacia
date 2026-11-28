use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

mod cancellation;
mod observers;
#[cfg(test)]
#[path = "tests/handle.rs"]
pub(crate) mod tests;
pub use cancellation::TweenCancellationToken;
pub use observers::TweenWait;
pub(crate) use observers::{LeaselessRetirement, Observers, RetirementCallbacks};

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

pub struct PlaybackLease {
    pub session: u64,
    pub id: SlotId,
    snapshot: Mutex<TweenSnapshot>,
    pub(crate) observers: Mutex<Observers>,
    pub cancel_requested: AtomicBool,
    /// Set with the result, so a tick can ask without taking the snapshot lock.
    terminated: AtomicBool,
    /// What a retirement outside the world reports. Ticks publish these rather
    /// than the whole snapshot, which only retirement and controls refresh.
    elapsed_bits: AtomicU64,
    completed_cycles: AtomicU64,
    pub managed_observer: AtomicU64,
    #[cfg(feature = "script-bridge")]
    pub(crate) callback_budget: Arc<crate::capacity::CallbackBudget>,
}

impl PlaybackLease {
    #[cfg(feature = "script-bridge")]
    pub fn reserve_managed_observer(&self, kind: usize) -> Result<bool, TweenError> {
        if kind > 1 {
            return Err(TweenError::InvalidValue);
        }
        let mut observers = self.observers.lock().unwrap_or_else(|p| p.into_inner());
        if observers.delivered {
            return Ok(false);
        }
        if observers.managed_reservations[kind].is_none() {
            observers.managed_reservations[kind] = Some(self.callback_budget.reserve(1)?);
        }
        Ok(true)
    }

    pub(crate) fn new(
        snapshot: TweenSnapshot,
        callback_budget: Arc<crate::capacity::CallbackBudget>,
    ) -> Self {
        // Only the managed observer reserves through its lease.
        #[cfg(not(feature = "script-bridge"))]
        drop(callback_budget);
        let lease = Self {
            session: snapshot.id.session,
            id: snapshot.id.slot,
            observers: Mutex::new(Observers::default()),
            cancel_requested: AtomicBool::new(false),
            terminated: AtomicBool::new(false),
            elapsed_bits: AtomicU64::new(snapshot.elapsed.to_bits()),
            completed_cycles: AtomicU64::new(snapshot.completed_cycles),
            managed_observer: AtomicU64::new(0),
            #[cfg(feature = "script-bridge")]
            callback_budget,
            snapshot: Mutex::new(snapshot),
        };
        // Some platforms allocate mutex storage on the first lock. Prepare it
        // during observer admission so retirement and dispatch allocate nothing.
        drop(lease.snapshot.lock().unwrap_or_else(|p| p.into_inner()));
        drop(lease.observers.lock().unwrap_or_else(|p| p.into_inner()));
        lease
    }

    pub(crate) fn identity(&self) -> TweenId {
        TweenId::new(self.session, self.id)
    }

    pub(crate) fn wait(
        self: &Arc<Self>,
        cancellation: Option<&TweenCancellationToken>,
    ) -> Result<TweenWait, TweenError> {
        let id = {
            let mut observers = self.observers.lock().unwrap_or_else(|p| p.into_inner());
            observers.next_waiter = observers
                .next_waiter
                .checked_add(1)
                .ok_or(TweenError::CapacityExceeded)?;
            // Tokens belong to playback, including after a particular future
            // is dropped. One subscription per token avoids accumulating work
            // when callers repeatedly obtain a wait for the same playback.
            if self.snapshot().result.is_none()
                && let Some(token) = cancellation
                && let hashbrown::hash_map::Entry::Vacant(entry) =
                    observers.cancellations.entry(token.identity())
                && let Some(subscription) = token.register(self)?
            {
                entry.insert(subscription);
            }
            observers.next_waiter
        };
        Ok(TweenWait {
            lease: Some(self.clone()),
            id,
        })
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
            self.publish_progress(value.elapsed, value.completed_cycles);
        }
    }

    #[inline]
    pub fn publish_progress(&self, elapsed: f64, completed_cycles: u64) {
        self.elapsed_bits
            .store(elapsed.to_bits(), Ordering::Relaxed);
        self.completed_cycles
            .store(completed_cycles, Ordering::Relaxed);
    }

    #[inline]
    pub fn is_terminated(&self) -> bool {
        self.terminated.load(Ordering::Acquire)
    }

    /// The outcome already decided for this playback, or a pending cancellation.
    #[inline]
    pub fn interruption(&self) -> Option<TweenOutcome> {
        if self.is_terminated() {
            return self.snapshot().result.map(|result| result.outcome);
        }
        self.cancel_requested
            .load(Ordering::Acquire)
            .then_some(TweenOutcome::Canceled)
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
        snapshot.elapsed = f64::from_bits(self.elapsed_bits.load(Ordering::Relaxed));
        snapshot.completed_cycles = self.completed_cycles.load(Ordering::Relaxed);
        let result = TweenResult {
            id: snapshot.id,
            outcome,
            elapsed: snapshot.elapsed,
            completed_cycles: snapshot.completed_cycles,
        };
        snapshot.state = TweenPlaybackState::Terminated;
        snapshot.result = Some(result);
        self.terminated.store(true, Ordering::Release);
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
        if let Some(notify) = retirement
            && let Err(error) =
                std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| notify(retired)))
        {
            self.observers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .failures
                .push(error);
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

    #[cfg(feature = "script-bridge")]
    pub fn observe_retirement(&self, notify: Box<dyn FnOnce(TweenSnapshot) + Send>) -> bool {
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

/// Identity and controls for one playback. A handle holds no playback state:
/// queries read the live playback and report nothing once it has retired. To
/// learn how a playback ended, take a wait or register an observer while it is
/// live, or read its `TweenTerminated` event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TweenHandle {
    id: TweenId,
}

impl TweenHandle {
    pub fn new(id: TweenId) -> Self {
        Self { id }
    }

    pub fn id(&self) -> TweenId {
        self.id
    }

    /// Resolves when this playback retires, or at once to `None` when it has
    /// already retired, because nothing retained its result.
    pub fn wait_async(
        &self,
        world: &mut World,
        cancellation: Option<&TweenCancellationToken>,
    ) -> Result<TweenWait, TweenError> {
        match crate::runtime::observe(world, self.id)? {
            Some(lease) => lease.wait(cancellation),
            None => Ok(TweenWait::retired()),
        }
    }

    /// Runs `callback` if this playback completes. Ignored once it has retired.
    pub fn on_complete(
        &self,
        world: &mut World,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&Self, TweenError> {
        // A replaced callback's captures may run destructors, so it drops here,
        // after the observer lock is released.
        drop(crate::runtime::register_retirement_callback(
            world,
            self.id,
            |callbacks, budget| callbacks.set_complete(Box::new(callback), budget),
        )?);
        Ok(self)
    }

    /// Runs `callback` when this playback retires. Ignored once it has retired.
    pub fn on_terminated(
        &self,
        world: &mut World,
        callback: impl Fn(&mut World, TweenResult) + Send + Sync + 'static,
    ) -> Result<&Self, TweenError> {
        drop(crate::runtime::register_retirement_callback(
            world,
            self.id,
            |callbacks, budget| callbacks.set_terminated(Box::new(callback), budget),
        )?);
        Ok(self)
    }

    pub fn is_active(&self, world: &World) -> bool {
        crate::runtime::is_active(world, self.id)
    }

    /// The live playback's state, or `None` once it has retired.
    pub fn get_snapshot(&self, world: &World) -> Option<TweenSnapshot> {
        crate::runtime::snapshot(world, self.id)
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
        if !self.id.is_valid() {
            return Err(TweenError::InvalidHandle);
        }
        let Some(snapshot) = self.get_snapshot(world) else {
            return Ok(());
        };
        if !snapshot.duration.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        self.seek(world, snapshot.duration * progress)
    }

    pub fn set_time_scale(&self, world: &mut World, time_scale: f32) -> Result<(), TweenError> {
        let time_scale = f64::from(time_scale);
        crate::error::validate_time(time_scale)?;
        crate::runtime::control(world, self, crate::runtime::Control::TimeScale(time_scale))
    }
}
