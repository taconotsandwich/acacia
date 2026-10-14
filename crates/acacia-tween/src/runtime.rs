use core::sync::atomic::{AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};

use acacia_ecs::{Resource, world::World};

use crate::{
    arena::Arena,
    bindings::TweenBindings,
    clip::TweenClip,
    error::TweenError,
    handle::{PlaybackLease, TweenHandle},
    id::SlotId,
    lifecycle::TweenOutcome,
    settings::{TweenClock, TweenUpdatePhase},
};

mod advancement;
mod capture;
mod ownership;
mod sampling;
pub(crate) mod session;
mod warp;
mod warped_callbacks;
mod writes;
use writes::WriteRecord;
mod callbacks;
mod events;
use events::Notification;
mod playback;
pub(crate) mod preview;
pub use preview::TweenPreview;
pub(crate) mod schedule;
mod target;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod world_target;
use callbacks::ScheduledNotification;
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
    dispatching: bool,
    reset_dispatching: bool,
    playbacks: Arena<Playback>,
    ordered: Vec<SlotId>,
    claims: Vec<SlotId>,
    step_sequence: u64,
    callbacks: VecDeque<Notification>,
    endings: Vec<Notification>,
    writes: Vec<WriteRecord>,
    retiring: Vec<(SlotId, TweenOutcome, f64)>,
    live_nodes: usize,
    live_writes: usize,
    live_callback_nodes: usize,
    scheduled: Vec<ScheduledNotification>,
}

impl Resource for TweenRuntime {}

impl Drop for TweenRuntime {
    fn drop(&mut self) {
        for (_, playback) in self.playbacks.iter_mut() {
            playback.lease.terminate(TweenOutcome::SessionReset);
            playback.lease.abandon_observers();
        }
        for notification in self
            .callbacks
            .iter()
            .chain(&self.endings)
            .chain(self.scheduled.iter().map(|event| &event.notification))
        {
            if let Notification::Termination { lease, .. } = notification {
                lease.abandon_observers();
            }
        }
    }
}

impl TweenRuntime {
    pub fn new(capacity: u32) -> Self {
        #[cfg(feature = "profiler")]
        acacia_profiler::scope::reserve(8, 1024);
        Self {
            session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            sequence: 0,
            dispatching: false,
            reset_dispatching: false,
            playbacks: Arena::new(capacity),
            ordered: Vec::with_capacity(capacity as usize),
            claims: Vec::with_capacity(capacity as usize),
            step_sequence: 0,
            callbacks: VecDeque::with_capacity(capacity as usize),
            scheduled: Vec::with_capacity(capacity as usize),
            endings: Vec::with_capacity(capacity as usize),
            writes: Vec::with_capacity(capacity as usize),
            retiring: Vec::with_capacity(capacity as usize),
            live_nodes: 0,
            live_writes: 0,
            live_callback_nodes: 0,
        }
    }

    pub fn active_count(&self) -> usize {
        self.playbacks.len()
    }
    pub(crate) fn snapshots(&self) -> impl ExactSizeIterator<Item = crate::TweenSnapshot> + '_ {
        self.playbacks
            .iter()
            .map(|(_, playback)| playback.lease.snapshot())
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
    session::ensure_creation_allowed(world)?;
    preview::collect_abandoned(world);
    crate::TweenPlugin::initialize(world, 4096)?;
    world
        .resource_scope::<TweenRuntime, _>(|world, runtime| {
            let duration = if clip.settings().repeat.legs == 0 {
                f64::INFINITY
            } else {
                clip.settings().delay + clip.content_duration() * clip.settings().repeat.legs as f64
            };
            let lease = Arc::new(PlaybackLease::new(
                runtime.session,
                SlotId::INVALID,
                duration,
                clip.settings().time_scale,
            ));
            let mut playback = Playback::compile(world, clip, bindings, lease, runtime.sequence)?;
            preview::check_conflicts(world, &playback)?;
            let next_sequence = runtime
                .sequence
                .checked_add(1)
                .ok_or(TweenError::CapacityExceeded)?;
            // Admission reserves a root only. Targets are claimed when their
            // leaf activates; future children cannot replace existing writers.
            if !runtime.playbacks.has_space() {
                return Err(TweenError::CapacityExceeded);
            }
            let id = runtime
                .playbacks
                .next_id()
                .ok_or(TweenError::CapacityExceeded)?;
            Arc::get_mut(&mut playback.lease)
                .expect("an unpublished playback exclusively owns its lease")
                .publish_id(id);
            let lease = playback.lease.clone();
            runtime.live_nodes += playback.nodes.len();
            runtime.live_writes += playback.write_capacity();
            runtime.live_callback_nodes += playback
                .nodes
                .iter()
                .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
                .count();
            runtime.provision(world);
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

impl TweenRuntime {
    fn provision(&mut self, world: &mut World) {
        // Creation owns buffer growth. Provision an ordinary full retirement,
        // including marker delivery and managed delegate-release records.
        let roots = self.playbacks.len() + 1;
        let notifications = roots + self.live_callback_nodes * 2;
        self.writes.reserve(self.live_writes);
        self.retiring.reserve(self.live_nodes + roots);
        self.scheduled.reserve(notifications);
        self.endings.reserve(notifications);
        self.callbacks.reserve(notifications);
        if let Some(queue) = world.get_resource_mut::<crate::CompletionQueueFfi>() {
            queue.pending.reserve(self.callbacks.len() + notifications);
        }
    }
}

/// Advance one time domain and update phase. User callbacks remain queued until
/// dispatch, allowing all native bookkeeping to finish before reentrant code.
pub fn advance(
    world: &mut World,
    delta: f64,
    clock: TweenClock,
    phase: TweenUpdatePhase,
) -> Result<(), TweenError> {
    advancement::run(world, delta, clock, phase)
}

/// Dispatch the current callback batch, preserving every other delivery when
/// user code panics. Reentrant work is dispatched in a later call.
pub fn dispatch(world: &mut World) -> Vec<Box<dyn core::any::Any + Send>> {
    let mut failures = Vec::new();
    dispatch_into(world, &mut failures);
    failures
}

pub(crate) fn dispatch_into(world: &mut World, sink: &mut impl crate::dispatch::Sink) {
    dispatch_mode(world, sink, false);
}

pub(crate) fn dispatch_mode(world: &mut World, sink: &mut impl crate::dispatch::Sink, reset: bool) {
    let Some(runtime) = world.get_resource_mut::<TweenRuntime>() else {
        return;
    };
    if runtime.dispatching && !reset || runtime.reset_dispatching {
        return;
    }
    let was_dispatching = runtime.dispatching;
    runtime.dispatching = true;
    runtime.reset_dispatching = reset;
    let session = runtime.session;
    let count = runtime.callbacks.len();
    for _ in 0..count {
        let callback = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|r| r.session == session)
            .and_then(|r| r.callbacks.pop_front());
        let Some(callback) = callback else {
            break;
        };
        callback.dispatch(world, sink);
    }
    if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
        runtime.dispatching = was_dispatching;
        runtime.reset_dispatching = false;
    }
}

/// Terminate each root that contains a writer for this entity, including paused
/// and not-yet-activated children. Uses the runtime's retained index scratch.
pub fn kill_all(world: &mut World, entity: acacia_core::Entity) {
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        runtime.ordered.clear();
        for (id, playback) in runtime.playbacks.iter_mut() {
            if playback.nodes.iter().any(|node| {
                matches!(&node.content,
                playback::NodeContent::Leaf { target, .. } if target.entity() == entity)
            }) {
                runtime.ordered.push(id);
            }
        }
        for i in 0..runtime.ordered.len() {
            runtime.retire(world, runtime.ordered[i], TweenOutcome::Killed);
        }
        runtime.flush_endings();
    });
}

pub fn copy_snapshots(world: &World, destination: &mut [crate::TweenSnapshot]) -> usize {
    let Some(runtime) = world.get_resource::<TweenRuntime>() else {
        return 0;
    };
    let mut written = 0;
    for (snapshot, output) in runtime.snapshots().zip(destination) {
        *output = snapshot;
        written += 1;
    }
    written
}

pub fn active_count(world: &World) -> u32 {
    world
        .get_resource::<TweenRuntime>()
        .map_or(0, |r| r.active_count() as u32)
}

pub fn reset(world: &mut World) -> crate::TweenDispatchReport {
    crate::TweenPlugin::reset(world)
}

fn retire_session(world: &mut World) {
    world.resource_scope::<TweenRuntime, _>(|world, runtime| {
        runtime.session = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        // Keep releases and terminal delivery, suppress user markers and pending
        // completion handlers from the ending session. Waiters still settle.
        for event in &mut runtime.callbacks {
            match event {
                Notification::Marker { suppressed, .. } => *suppressed = true,
                Notification::Termination {
                    suppress_completion,
                    ..
                } => {
                    *suppress_completion = true;
                }
                Notification::Release { .. } => {}
            }
        }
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
            let original_duration = playback.duration();
            let completing = matches!(&control, Control::Complete);
            let through = match control {
                Control::Seek(seconds) => Some(seconds),
                Control::Complete => Some(playback.completion_duration()),
                _ => None,
            };
            if let Some(through) = through {
                if !runtime.claim(world, lease.id, through, None) {
                    runtime.flush_endings();
                    return Ok(());
                }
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
                    Ok(_) => {
                        playback.skip_callbacks_through(playback.elapsed);
                        None
                    }
                    Err(outcome) => Some(outcome),
                },
                Control::Complete => {
                    let previous = playback.elapsed;
                    let first = !playback.started;
                    let duration = playback.duration();
                    match playback.evaluate(world, duration, false) {
                        Ok(_) => {
                            runtime.scheduled.clear();
                            playback.collect_callbacks(
                                previous,
                                duration,
                                first,
                                &mut runtime.scheduled,
                            );
                            runtime.scheduled.sort_unstable_by(|a, b| {
                                a.at.total_cmp(&b.at)
                                    .then_with(|| a.root_order.cmp(&b.root_order))
                                    .then_with(|| a.order.cmp(&b.order))
                            });
                            runtime.callbacks.extend(
                                runtime.scheduled.drain(..).map(|event| event.notification),
                            );
                            Some(TweenOutcome::Completed)
                        }
                        Err(outcome) => Some(outcome),
                    }
                }
            };
            playback.update_snapshot();
            if completing {
                let mut snapshot = lease.snapshot();
                snapshot.duration = original_duration;
                lease.store(snapshot);
            }
            if let Some(outcome) = outcome {
                runtime.retire(world, lease.id, outcome);
            }
            runtime.flush_endings();
            Ok(())
        })
        .ok_or(TweenError::InvalidHandle)?
}
