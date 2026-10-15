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
pub(crate) use advancement::maintain;
mod capture;
pub(crate) mod definition;
pub(crate) mod diagnostics;
mod ordering;
mod ownership;
mod ownership_index;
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
mod storage;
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
    scheduled_diagnostics: [diagnostics::TweenAdvanceDiagnostic; 8],
    playbacks: Arena<Playback>,
    ordered: Vec<SlotId>,
    domain_order: ordering::DomainOrder,
    storage: storage::StoragePool,
    claims: Vec<SlotId>,
    claim_seen: Vec<u64>,
    claim_epoch: u64,
    ownership: ownership_index::OwnershipIndex,
    step_sequence: u64,
    limits: crate::TweenCapacity,
    callback_budget: Arc<crate::capacity::CallbackBudget>,
    live_sequences: u32,
    in_flight_notifications: usize,
    callbacks: VecDeque<Notification>,
    endings: Vec<Notification>,
    writes: Vec<WriteRecord>,
    retiring: Vec<(SlotId, TweenOutcome, f64)>,
    live_nodes: usize,
    live_writes: usize,
    live_callback_nodes: usize,
    live_outputs: usize,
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
        Self::with_capacity(capacity.into()).expect("valid tween capacities")
    }

    pub fn with_capacity(limits: crate::TweenCapacity) -> Result<Self, TweenError> {
        let capacity = limits.validate()?;
        #[cfg(feature = "profiler")]
        acacia_profiler::scope::reserve(8, 1024);
        Ok(Self {
            session: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            sequence: 0,
            dispatching: false,
            reset_dispatching: false,
            scheduled_diagnostics: diagnostics::empty(),
            playbacks: Arena::new(capacity),
            ordered: Vec::with_capacity(capacity as usize),
            domain_order: ordering::DomainOrder::new(capacity as usize),
            storage: storage::StoragePool::new(capacity as usize, limits.timeline_nodes as usize),
            claims: Vec::with_capacity(capacity as usize),
            claim_seen: vec![0; capacity as usize],
            claim_epoch: 0,
            ownership: ownership_index::OwnershipIndex::default(),
            step_sequence: 0,
            limits,
            callback_budget: crate::capacity::CallbackBudget::new(limits.callbacks),
            live_sequences: 0,
            in_flight_notifications: 0,
            callbacks: VecDeque::with_capacity(limits.pending_notifications as usize),
            scheduled: Vec::with_capacity(limits.pending_notifications as usize),
            endings: Vec::with_capacity(limits.pending_notifications as usize),
            writes: Vec::with_capacity(capacity as usize),
            retiring: Vec::with_capacity(capacity as usize),
            live_nodes: 0,
            live_writes: 0,
            live_callback_nodes: 0,
            live_outputs: 0,
        })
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

    pub fn limits(&self) -> crate::TweenCapacity {
        self.limits
    }

    pub(crate) fn statistics(&self, world: &World) -> crate::TweenStatistics {
        crate::TweenStatistics {
            live_tweens: self.active_count() as u32 - self.live_sequences,
            live_sequences: self.live_sequences,
            reserved_callbacks: self.callback_budget.used(),
            pending_notifications: self.pending_count(world) as u32,
        }
    }

    fn pending_count(&self, world: &World) -> usize {
        world
            .get_resource::<crate::output::OutputQueue>()
            .map_or(0, |q| q.pending_count())
            + self.callbacks.len()
            + self.endings.len()
            + self.scheduled.len()
            + self.in_flight_notifications
            + world
                .get_resource::<crate::CompletionQueueFfi>()
                .map_or(0, |q| q.pending.len())
    }

    fn require_output_space(&self, world: &World, additional: usize) -> Result<(), TweenError> {
        if additional == 0 {
            return Ok(());
        }
        let reserved = self.active_count()
            + self.live_callback_nodes
            + world
                .get_resource::<crate::output::OutputQueue>()
                .map_or(0, |q| q.preview_writers * 2);
        if self.pending_count(world) + reserved + additional
            > self.limits.pending_notifications as usize
        {
            Err(TweenError::CapacityExceeded)
        } else {
            Ok(())
        }
    }

    fn marker_budget(&self, world: &World) -> usize {
        (self.limits.pending_notifications as usize).saturating_sub(
            self.pending_count(world)
                + self.active_count()
                + self.live_callback_nodes
                + self.live_outputs
                + world
                    .get_resource::<crate::output::OutputQueue>()
                    .map_or(0, |q| q.preview_writers * 2),
        )
    }
}

pub(crate) fn play(
    world: &mut World,
    clip: &TweenClip,
    bindings: &TweenBindings,
) -> Result<TweenHandle, TweenError> {
    session::ensure_creation_allowed(world)?;
    preview::collect_abandoned(world);
    crate::TweenPlugin::ensure_initialized(world)?;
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
                runtime.callback_budget.clone(),
            ));
            let storage = runtime.storage.take(clip.prepared()?.nodes.len());
            let mut playback =
                Playback::compile(world, clip, bindings, lease, runtime.sequence, storage)?;
            preview::check_conflicts(world, &playback)?;
            let is_sequence = matches!(playback.nodes[0].content, playback::NodeContent::Sequence);
            let roots = if is_sequence {
                runtime.live_sequences
            } else {
                runtime.active_count() as u32 - runtime.live_sequences
            };
            let limit = if is_sequence {
                runtime.limits.sequences
            } else {
                runtime.limits.tweens
            };
            let markers = playback
                .nodes
                .iter()
                .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
                .count();
            let outputs = playback.output_count();
            if roots >= limit
                || runtime.live_nodes + playback.nodes.len()
                    > runtime.limits.timeline_nodes as usize
                || runtime.marker_budget(world) < markers + outputs * 2 + 1
            {
                return Err(TweenError::CapacityExceeded);
            }
            playback.marker_reservations = Some(
                runtime
                    .callback_budget
                    .reserve((markers + outputs) as u32)?,
            );
            let next_sequence = runtime
                .sequence
                .checked_add(1)
                .ok_or(TweenError::CapacityExceeded)?;
            // Admission reserves a root only. Targets are claimed when their
            // leaf activates; future children cannot replace existing writers.
            if !runtime.playbacks.has_space() {
                return Err(TweenError::CapacityExceeded);
            }
            playback.prepare_targets(world)?;
            let id = runtime
                .playbacks
                .next_id()
                .ok_or(TweenError::CapacityExceeded)?;
            Arc::get_mut(&mut playback.lease)
                .expect("an unpublished playback exclusively owns its lease")
                .publish_id(id);
            playback.set_output_owners();
            let lease = playback.lease.clone();
            runtime.live_nodes += playback.nodes.len();
            runtime.live_sequences += u32::from(is_sequence);
            runtime.live_writes += playback.write_capacity();
            runtime.live_outputs += outputs;
            runtime.live_callback_nodes += outputs
                + playback
                    .nodes
                    .iter()
                    .filter(|node| matches!(node.content, playback::NodeContent::Callback(_)))
                    .count();
            runtime.provision(world);
            runtime.ownership.insert(id, &playback);
            runtime
                .domain_order
                .insert(id, clip.settings().clock, clip.settings().update_phase);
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
        self.writes.reserve(self.live_writes);
        self.retiring.reserve(self.live_nodes + roots);
        if let Some(queue) = world.get_resource_mut::<crate::CompletionQueueFfi>() {
            queue.pending.reserve(
                (self.limits.pending_notifications as usize).saturating_sub(queue.pending.len()),
            );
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

pub(crate) fn preflight(
    world: &World,
    delta: f64,
    clock: TweenClock,
    phase: Option<TweenUpdatePhase>,
) -> Result<(), TweenError> {
    measure_stage!(Preflight);
    let Some(runtime) = world.get_resource::<TweenRuntime>() else {
        return Ok(());
    };
    if runtime.live_outputs != 0 {
        let outputs = runtime
            .playbacks
            .iter()
            .filter(|(_, p)| {
                p.advances_in(clock, phase.unwrap_or(p.nodes[0].settings.update_phase))
            })
            .map(|(_, p)| p.new_outputs(world))
            .sum();
        runtime.require_output_space(world, outputs)?;
    }
    let mut remaining = runtime.marker_budget(world);
    for (_, playback) in runtime.playbacks.iter() {
        if !playback.nodes[0].has_callbacks
            || !playback.advances_in(
                clock,
                phase.unwrap_or(playback.nodes[0].settings.update_phase),
            )
            || playback.lease.snapshot().result.is_some()
            || playback.lease.cancel_requested.load(Ordering::Acquire)
            || playback.validate_targets(world).is_err()
        {
            continue;
        }
        let end = (playback.elapsed + delta * playback.time_scale).min(f64::MAX);
        remaining -=
            playback.count_callbacks(playback.elapsed, end, !playback.started, remaining)?;
    }
    Ok(())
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
    measure_stage!(Delivery);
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
    let outputs = world
        .get_resource_mut::<crate::output::OutputQueue>()
        .map_or(0, |q| q.begin_dispatch());
    for _ in 0..outputs {
        if world
            .get_resource::<TweenRuntime>()
            .is_none_or(|r| r.session != session)
        {
            break;
        }
        let sample = world
            .get_resource_mut::<crate::output::OutputQueue>()
            .and_then(|q| q.pop());
        if let Some(sample) = sample {
            world
                .get_resource_mut::<TweenRuntime>()
                .expect("dispatching runtime")
                .in_flight_notifications += 1;
            sample.dispatch(world, sink);
            if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
                runtime.in_flight_notifications -= 1;
            }
        }
    }
    for _ in 0..count {
        let callback = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|r| r.session == session)
            .and_then(|r| {
                let event = r.callbacks.pop_front()?;
                r.in_flight_notifications += 1;
                Some(event)
            });
        let Some(callback) = callback else {
            break;
        };
        callback.dispatch(world, sink);
        if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
            runtime.in_flight_notifications -= 1;
        }
    }
    if let Some(runtime) = world.get_resource_mut::<TweenRuntime>() {
        runtime.dispatching = was_dispatching;
        runtime.reset_dispatching = false;
    }
}

/// Terminate each root that contains a writer for this entity, including paused
/// and not-yet-activated children. Uses the runtime's retained index scratch.
pub fn kill_all(world: &mut World, entity: acacia_core::Entity) {
    if entity == acacia_core::Entity::PLACEHOLDER {
        return;
    }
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
        runtime.scheduled_diagnostics = diagnostics::empty();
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
                Notification::Release { .. } | Notification::OutputRelease { .. } => {}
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
            if matches!(control, Control::Seek(_) | Control::Complete) {
                let outputs = runtime
                    .playbacks
                    .get(lease.id)
                    .ok_or(TweenError::InvalidHandle)?
                    .new_outputs(world);
                runtime.require_output_space(world, outputs)?;
            }
            let marker_budget = runtime.marker_budget(world);
            let playback = runtime
                .playbacks
                .get_mut(lease.id)
                .ok_or(TweenError::InvalidHandle)?;
            let original_duration = playback.duration();
            let completing = matches!(&control, Control::Complete);
            let through = match control {
                Control::Seek(seconds) => Some(seconds),
                Control::Complete => Some(playback.prepare_completion(marker_budget)?),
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
