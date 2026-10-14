use core::sync::atomic::{AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};

use acacia_ecs::{Resource, world::World};

use crate::{
    arena::Arena,
    bindings::TweenBindings,
    clip::TweenClip,
    error::TweenError,
    handle::{PlaybackLease, TweenHandle},
    lifecycle::TweenOutcome,
    pool::TweenId,
    settings::{TweenClock, TweenConflictPolicy, TweenUpdatePhase},
};

mod callbacks;
mod events;
use events::Notification;
mod playback;
pub(crate) mod schedule;
mod target;
use callbacks::ScheduledCallback;
use playback::Playback;

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

pub(crate) enum Control {
    Pause,
    Resume,
    Terminate(TweenOutcome),
    Complete,
    Seek(f64),
    TimeScale(f64),
}

pub struct TweenRuntime {
    session: u64,
    sequence: u64,
    playbacks: Arena<Playback>,
    ordered: Vec<TweenId>,
    callbacks: VecDeque<Notification>,
    endings: Vec<Notification>,
    scheduled: Vec<ScheduledCallback>,
}

impl Resource for TweenRuntime {}

impl TweenRuntime {
    pub fn new(capacity: u32) -> Self {
        Self {
            session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            sequence: 0,
            playbacks: Arena::new(capacity),
            ordered: Vec::with_capacity(capacity as usize),
            callbacks: VecDeque::with_capacity(capacity as usize),
            scheduled: Vec::with_capacity(capacity as usize),
            endings: Vec::with_capacity(capacity as usize),
        }
    }

    pub fn active_count(&self) -> usize {
        self.playbacks.len()
    }
    pub fn capacity(&self) -> usize {
        self.playbacks.capacity()
    }
}

pub(crate) fn play(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    if world.get_resource::<TweenRuntime>().is_none() {
        world.insert_resource(TweenRuntime::new(4096));
    }
    world
        .resource_scope::<TweenRuntime, _>(|world, runtime| {
            let duration = if clip.settings().cycles == 0 {
                f64::INFINITY
            } else {
                clip.settings().delay + clip.content_duration() * clip.settings().cycles as f64
            };
            let lease = Arc::new(PlaybackLease::new(
                runtime.session,
                TweenId::INVALID,
                duration,
                clip.settings().time_scale,
            ));
            let mut playback = Playback::compile(world, clip, bindings, lease, runtime.sequence)?;
            let next_sequence = runtime
                .sequence
                .checked_add(1)
                .ok_or(TweenError::CapacityExceeded)?;
            let policy = clip.settings().conflict;
            runtime.ordered.clear();
            for (other_id, other) in runtime.playbacks.iter_mut() {
                if playback.conflicts(other) {
                    if policy == TweenConflictPolicy::Reject {
                        return Err(TweenError::ConflictingTarget);
                    }
                    if policy == TweenConflictPolicy::Replace {
                        runtime.ordered.push(other_id);
                    }
                }
            }
            if !runtime.playbacks.has_space()
                && !runtime.ordered.iter().any(|id| id.generation != u32::MAX)
            {
                return Err(TweenError::CapacityExceeded);
            }
            for i in 0..runtime.ordered.len() {
                runtime.retire(world, runtime.ordered[i], TweenOutcome::Replaced);
            }
            runtime.flush_endings();
            let id = runtime
                .playbacks
                .next_id()
                .ok_or(TweenError::CapacityExceeded)?;
            Arc::get_mut(&mut playback.lease)
                .expect("an unpublished playback exclusively owns its lease")
                .id = id;
            let lease = playback.lease.clone();
            let allocated = runtime
                .playbacks
                .insert(playback)
                .ok_or(TweenError::CapacityExceeded)?;
            debug_assert_eq!(allocated, id);
            runtime.sequence = next_sequence;
            Ok(TweenHandle { lease: Some(lease) })
        })
        .ok_or(TweenError::MissingBinding)?
}

/// Advance one time domain and update phase. User callbacks remain queued until
/// dispatch, allowing all native bookkeeping to finish before reentrant code.
pub fn advance(
    world: &mut World,
    delta: f64,
    clock: TweenClock,
    phase: TweenUpdatePhase,
) -> Result<(), TweenError> {
    crate::error::validate_time(delta)?;
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        runtime.ordered.clear();
        runtime.ordered.extend_from_slice(runtime.playbacks.ids());
        runtime
            .ordered
            .sort_unstable_by_key(|id| runtime.playbacks.get(*id).map(|p| p.sequence));
        runtime.scheduled.clear();
        for i in 0..runtime.ordered.len() {
            let id = runtime.ordered[i];
            let Some(playback) = runtime.playbacks.get_mut(id) else {
                continue;
            };
            let invalid = playback.validate_targets(world).err();
            let root = &playback.nodes[0];
            let outcome = if let Some(result) = playback.lease.snapshot().result {
                Some(result.outcome)
            } else if playback.lease.cancel_requested.load(Ordering::Acquire) {
                Some(TweenOutcome::Canceled)
            } else if invalid.is_some() {
                invalid
            } else if playback.paused
                || playback.time_scale == 0.0
                || root.settings.clock != clock
                || root.settings.update_phase != phase
            {
                None
            } else {
                let previous = playback.elapsed;
                let next = previous + delta * playback.time_scale;
                let first = !playback.started;
                match playback.evaluate(world, next, false) {
                    Ok(completed) => {
                        playback.collect_callbacks(previous, next, first, &mut runtime.scheduled);
                        completed.then_some(TweenOutcome::Completed)
                    }
                    Err(outcome) => Some(outcome),
                }
            };
            if let Some(outcome) = outcome {
                runtime.retire(world, id, outcome);
            }
        }
        runtime
            .scheduled
            .sort_unstable_by(|a, b| a.at.total_cmp(&b.at).then_with(|| a.order.cmp(&b.order)));
        runtime.callbacks.extend(
            runtime
                .scheduled
                .drain(..)
                .map(|event| Notification::Marker(event.callback)),
        );
        runtime.flush_endings();
    });
    Ok(())
}

/// Dispatch the current callback batch, preserving every other delivery when
/// user code panics. Reentrant work is dispatched in a later call.
pub fn dispatch(world: &mut World) -> Vec<Box<dyn core::any::Any + Send>> {
    let count = world
        .get_resource::<TweenRuntime>()
        .map_or(0, |r| r.callbacks.len());
    let mut failures = Vec::new();
    for _ in 0..count {
        let callback = world
            .get_resource_mut::<TweenRuntime>()
            .and_then(|r| r.callbacks.pop_front());
        let Some(callback) = callback else {
            break;
        };
        callback.dispatch(world, &mut failures);
    }
    failures
}

pub fn reset(world: &mut World) {
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        runtime.session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        // Keep releases and terminal delivery, suppress user markers and pending
        // completion handlers from the ending session. Waiters still settle.
        runtime.callbacks.retain_mut(|event| match event {
            Notification::Marker(_) => false,
            Notification::Termination {
                suppress_completion,
                ..
            } => {
                *suppress_completion = true;
                true
            }
            #[cfg(feature = "ffi")]
            Notification::Release(_) => true,
        });
        runtime.ordered.clear();
        runtime.ordered.extend_from_slice(runtime.playbacks.ids());
        for i in 0..runtime.ordered.len() {
            runtime.retire(world, runtime.ordered[i], TweenOutcome::SessionReset);
        }
        runtime.flush_endings();
    });
}

pub(crate) fn control(
    world: &mut World,
    handle: &TweenHandle,
    control: Control,
) -> Result<(), TweenError> {
    let lease = handle.lease.as_ref().ok_or(TweenError::InvalidHandle)?;
    if lease.snapshot().result.is_some() {
        return Ok(());
    }
    world
        .resource_scope::<TweenRuntime, _>(|world, runtime| {
            if runtime.session != lease.session {
                return Err(TweenError::InvalidHandle);
            }
            let playback = runtime
                .playbacks
                .get_mut(lease.id)
                .ok_or(TweenError::InvalidHandle)?;
            let outcome = match control {
                Control::Pause => {
                    playback.paused = true;
                    None
                }
                Control::Resume => {
                    playback.paused = false;
                    None
                }
                Control::TimeScale(scale) => {
                    playback.time_scale = scale;
                    None
                }
                Control::Terminate(outcome) => Some(outcome),
                Control::Seek(seconds) => match playback.evaluate(world, seconds, true) {
                    Ok(completed) => completed.then_some(TweenOutcome::Completed),
                    Err(outcome) => Some(outcome),
                },
                Control::Complete => {
                    let duration = playback.duration();
                    if !duration.is_finite() {
                        return Err(TweenError::InvalidTime);
                    }
                    match playback.evaluate(world, duration, false) {
                        Ok(_) => Some(TweenOutcome::Completed),
                        Err(outcome) => Some(outcome),
                    }
                }
            };
            playback.update_snapshot();
            if let Some(outcome) = outcome {
                runtime.retire(world, lease.id, outcome);
                runtime.flush_endings();
            }
            Ok(())
        })
        .ok_or(TweenError::InvalidHandle)?
}
