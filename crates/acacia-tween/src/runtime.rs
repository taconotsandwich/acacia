use core::sync::atomic::{AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};

use acacia_ecs::{Resource, world::World};

use crate::{
    arena::Arena,
    error::TweenError,
    handle::{PlaybackLease, TweenHandle},
    id::{SlotId, TweenId},
    lifecycle::TweenOutcome,
    settings::{TweenClock, TweenUpdatePhase},
};

mod admission;
mod budget;
pub(crate) use admission::{play, play_node, play_nodes};
use budget::ExternalPending;
mod advancement;
pub(crate) use advancement::run_manual;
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
    instance: u64,
    session: u64,
    sequence: u64,
    dispatching: bool,
    reset_dispatching: bool,
    scheduled_diagnostics: [diagnostics::TweenAdvanceDiagnostic; 8],
    playbacks: Arena<Playback>,
    ordered: Vec<SlotId>,
    domain_order: ordering::DomainOrder,
    schedules: [advancement::DomainSchedule; ordering::DomainOrder::COUNT],
    /// Moves whenever a root joins, leaves or is controlled, voiding the schedules.
    schedule_epoch: u64,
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
    live_field_writers: usize,
    /// Moves each time a tween may have written a named field.
    field_epoch: u64,
    /// The epochs of the last maintenance pass, cleared when a root joins.
    reaped_at: Option<(u64, u64)>,
    /// Roots whose targets can go bad without any epoch moving.
    unguarded_roots: usize,
    /// Roots that have a lease, plus any since retired, which the next pass drops.
    observed: Vec<SlotId>,
    /// Plain plays known to fit the notification budget, so each need not look up
    /// the queues it depends on. Anything that may fill a queue clears this.
    play_headroom: usize,
    /// Retirements the event and completion queues can still take without
    /// growing, counted so a play need not look those queues up to check.
    retirement_headroom: usize,
    /// Set once the resources and events this runtime relies on are in the world.
    installed: bool,
    /// Mirrors of world state a play must respect, so the usual case can skip
    /// looking up the resources that hold it.
    resetting: bool,
    previews_open: bool,
    scheduled: Vec<ScheduledNotification>,
}

impl Resource for TweenRuntime {}

impl Drop for TweenRuntime {
    fn drop(&mut self) {
        for (_, playback) in self.playbacks.iter_mut() {
            playback.update_snapshot();
            if let Some(lease) = &playback.lease {
                lease.terminate(TweenOutcome::SessionReset);
                lease.abandon_observers();
            }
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
        let instance = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        Ok(Self {
            instance,
            session: instance,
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
            schedules: Default::default(),
            schedule_epoch: 1,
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
            live_field_writers: 0,
            field_epoch: 0,
            reaped_at: None,
            unguarded_roots: 0,
            observed: Vec::new(),
            play_headroom: 0,
            retirement_headroom: 0,
            installed: false,
            resetting: false,
            previews_open: false,
        })
    }

    pub(crate) fn is_installed(&self) -> bool {
        self.installed
    }

    pub(crate) fn mark_installed(&mut self, resetting: bool) {
        self.installed = true;
        self.resetting = resetting;
    }

    /// Whether a play needs none of the checks that look up other resources.
    #[inline]
    fn accepts_plays_directly(&self) -> bool {
        self.installed && !self.resetting && !self.previews_open
    }

    pub fn active_count(&self) -> usize {
        self.playbacks.len()
    }
    pub(crate) fn snapshots(&self) -> impl ExactSizeIterator<Item = crate::TweenSnapshot> + '_ {
        self.playbacks
            .iter()
            .map(|(_, playback)| playback.current_snapshot())
    }

    /// The live playback an identity names. Retired slots and earlier sessions
    /// name nothing, and a saturated slot retires rather than reviving old IDs.
    fn live(&self, id: TweenId) -> Option<&Playback> {
        (self.session == id.session)
            .then(|| self.playbacks.get(id.slot))
            .flatten()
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
        self.pending_count_with(ExternalPending::of(world))
    }

    fn pending_count_with(&self, external: ExternalPending) -> usize {
        external.queued
            + self.callbacks.len()
            + self.endings.len()
            + self.scheduled.len()
            + self.in_flight_notifications
    }

    fn require_output_space(&self, world: &World, additional: usize) -> Result<(), TweenError> {
        if additional == 0 {
            return Ok(());
        }
        let external = ExternalPending::of(world);
        let reserved =
            self.active_count() + self.live_callback_nodes + external.preview_writers * 2;
        if self.pending_count_with(external) + reserved + additional
            > self.limits.pending_notifications as usize
        {
            Err(TweenError::CapacityExceeded)
        } else {
            Ok(())
        }
    }

    fn marker_budget(&self, world: &World) -> usize {
        self.marker_budget_with(ExternalPending::of(world))
    }

    fn marker_budget_with(&self, external: ExternalPending) -> usize {
        (self.limits.pending_notifications as usize).saturating_sub(
            self.pending_count_with(external)
                + self.active_count()
                + self.live_callback_nodes
                + self.live_outputs
                + external.preview_writers * 2,
        )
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
    #[cfg(feature = "profiler")]
    let _scope = acacia_profiler::scope::ScopeGuard::new_static("tween_preflight");
    let Some(runtime) = world.get_resource::<TweenRuntime>() else {
        return Ok(());
    };
    // Every live writer needing a new sample is the worst case. Only when that
    // does not fit is it worth counting which writers already have one.
    if runtime.live_outputs != 0
        && runtime
            .require_output_space(world, runtime.live_outputs)
            .is_err()
    {
        let outputs = runtime
            .playbacks
            .iter()
            .filter(|(_, p)| p.advances_in(clock, phase.unwrap_or(p.phase)))
            .map(|(_, p)| p.new_outputs(world))
            .sum();
        runtime.require_output_space(world, outputs)?;
    }
    if runtime.live_callback_nodes == 0 {
        return Ok(());
    }
    let mut remaining = runtime.marker_budget(world);
    for (_, playback) in runtime.playbacks.iter() {
        if !playback.has_callbacks
            || !playback.advances_in(clock, phase.unwrap_or(playback.phase))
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
    runtime.play_headroom = 0;
    runtime.reset_dispatching = reset;
    let instance = runtime.instance;
    let session = runtime.session;
    let count = runtime.callbacks.len();
    let outputs = world
        .get_resource_mut::<crate::output::OutputQueue>()
        .map_or(0, |q| q.begin_dispatch());
    // A delivery stays in flight until the next lookup, so each one costs a
    // single visit to the runtime however its callback left the world.
    let mut in_flight = 0;
    for _ in 0..outputs {
        let Some(runtime) = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|runtime| runtime.instance == instance)
        else {
            in_flight = 0;
            break;
        };
        runtime.in_flight_notifications -= std::mem::take(&mut in_flight);
        if runtime.session != session {
            break;
        }
        runtime.in_flight_notifications += 1;
        in_flight = 1;
        let Some(sample) = world
            .get_resource_mut::<crate::output::OutputQueue>()
            .and_then(|q| q.pop())
        else {
            break;
        };
        sample.dispatch(world, sink);
    }
    if in_flight != 0 {
        if let Some(runtime) = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|runtime| runtime.instance == instance)
        {
            runtime.in_flight_notifications -= in_flight;
        }
    }
    for _ in 0..count {
        let callback = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|r| r.instance == instance && r.session == session)
            .and_then(|r| {
                let event = r.callbacks.pop_front()?;
                r.in_flight_notifications += 1;
                Some(event)
            });
        let Some(callback) = callback else {
            break;
        };
        callback.dispatch(world, sink);
        if let Some(runtime) = world
            .get_resource_mut::<TweenRuntime>()
            .filter(|runtime| runtime.instance == instance)
        {
            runtime.in_flight_notifications -= 1;
        }
    }
    if let Some(runtime) = world
        .get_resource_mut::<TweenRuntime>()
        .filter(|runtime| runtime.instance == instance)
    {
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
                }
                | Notification::Retirement {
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

/// Runs `register` on the retirement callbacks of a live playback. They stay on
/// the playback until something needs a lease, so registering one costs no more
/// than the callback and adds nothing to a tick. Ignored once it has retired.
pub(crate) fn register_retirement_callback<R>(
    world: &mut World,
    id: TweenId,
    register: impl FnOnce(
        &mut crate::handle::RetirementCallbacks,
        &Arc<crate::capacity::CallbackBudget>,
    ) -> Result<R, TweenError>,
) -> Result<Option<R>, TweenError> {
    if !id.is_valid() {
        return Err(TweenError::InvalidHandle);
    }
    let Some(runtime) = world.get_resource_mut::<TweenRuntime>() else {
        return Ok(None);
    };
    if runtime.session != id.session {
        return Ok(None);
    }
    let Some(playback) = runtime.playbacks.get_mut(id.slot) else {
        return Ok(None);
    };
    if let Some(lease) = &playback.lease {
        let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
        if observers.delivered {
            return Ok(None);
        }
        return register(&mut observers.callbacks, &runtime.callback_budget).map(Some);
    }
    let retirement = playback.retirement.get_or_insert_default();
    register(&mut retirement.callbacks, &runtime.callback_budget).map(Some)
}

/// The lease for a live playback, created on first use. `None` once it has
/// retired, which is an ordinary answer rather than an error.
pub(crate) fn observe(
    world: &mut World,
    id: TweenId,
) -> Result<Option<Arc<PlaybackLease>>, TweenError> {
    if !id.is_valid() {
        return Err(TweenError::InvalidHandle);
    }
    let Some(runtime) = world.get_resource_mut::<TweenRuntime>() else {
        return Ok(None);
    };
    if runtime.session != id.session {
        return Ok(None);
    }
    let budget = runtime.callback_budget.clone();
    let Some(playback) = runtime.playbacks.get_mut(id.slot) else {
        return Ok(None);
    };
    if playback.lease.is_none() {
        runtime.observed.push(id.slot);
    }
    Ok(Some(playback.observe(&budget)))
}

pub(crate) fn is_active(world: &World, id: TweenId) -> bool {
    snapshot(world, id).is_some_and(|snapshot| snapshot.result.is_none())
}

pub(crate) fn snapshot(world: &World, id: TweenId) -> Option<crate::TweenSnapshot> {
    world
        .get_resource::<TweenRuntime>()?
        .live(id)
        .map(Playback::current_snapshot)
}

pub(crate) fn control(
    world: &mut World,
    handle: &TweenHandle,
    control: Control,
) -> Result<(), TweenError> {
    let id = handle.id();
    if !id.is_valid() {
        return Err(TweenError::InvalidHandle);
    }
    let slot = id.slot;
    world
        .resource_scope::<TweenRuntime, _>(|world, runtime| {
            // A retired playback has nothing left to control.
            if runtime
                .live(id)
                .is_none_or(|playback| playback.current_snapshot().result.is_some())
            {
                return Ok(());
            }
            if matches!(control, Control::Seek(_) | Control::Complete) {
                let outputs = runtime
                    .playbacks
                    .get(slot)
                    .ok_or(TweenError::InvalidHandle)?
                    .new_outputs(world);
                runtime.require_output_space(world, outputs)?;
            }
            let marker_budget = runtime.marker_budget(world);
            runtime.schedule_epoch += 1;
            runtime.play_headroom = 0;
            let playback = runtime
                .playbacks
                .get_mut(slot)
                .ok_or(TweenError::InvalidHandle)?;
            let through = match control {
                Control::Seek(seconds) => Some(seconds),
                Control::Complete => Some(playback.prepare_completion(marker_budget)?),
                _ => None,
            };
            if let Some(through) = through {
                if !runtime.claim(world, slot, through, None) {
                    runtime.flush_endings();
                    return Ok(());
                }
            }
            let playback = runtime
                .playbacks
                .get_mut(slot)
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
            let fields_written = playback.field_writers != 0;
            if let Some(outcome) = outcome {
                runtime.retire(world, slot, outcome);
            }
            runtime.note_field_writes(fields_written);
            runtime.flush_endings();
            Ok(())
        })
        .unwrap_or(Ok(()))
}
