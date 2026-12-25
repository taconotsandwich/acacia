//! What the brain of a Rust script runs on.

use std::num::NonZeroU32;

use acacia_core::Entity;
use acacia_ecs::{Resource, WorldAccess};

use super::{NativeTaskBindError, NativeTaskBindings, NativeTaskSet, TaskCommand, TaskWorld};
use crate::ecs::{BehaviorInstance, BehaviorInstanceHandle, BehaviorOwner, BehaviorRuntimeSet};
use crate::graph::StateId;
use crate::typed_task::AssetTypeLookup;
use crate::{
    BehaviorClock, BehaviorGraph, BehaviorOutcome, BehaviorVm, ExecutionId, ExecutionPhase, ExitCause,
    FeedbackRejected, LayerStatus, LeafResult, PausePolicy, VmError, VmYield,
};

/// The host's side of every Rust brain, as functions of the image that owns
/// the world. `BehaviorPlugin` inserts it, and an `AgentBrain` runs its
/// execution through nothing else.
///
/// The host makes, locks and drops each `BehaviorInstance`; a brain has an
/// opaque handle to it. So what the world keeps of a brain has no code and no
/// allocation of the script's image, which may be a library that goes before
/// the world does.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct BehaviorSeam {
    pub(crate) bind: BindTasks,
    pub(crate) open: fn(BehaviorOwner, &BehaviorGraph, NativeTaskBindings) -> BehaviorInstanceHandle,
    pub(crate) hold: fn(&BehaviorInstanceHandle, &dyn Fn(TaskCommand)),
    pub(crate) let_go: fn(&BehaviorInstanceHandle, &dyn Fn(TaskCommand)),
    pub(crate) run: fn(&BehaviorInstanceHandle, &TaskWorld<'_>, Operation<'_>) -> Result<Progress, VmError>,
    pub(crate) cancel: fn(&BehaviorInstanceHandle),
    pub(crate) end_tasks: fn(&BehaviorInstanceHandle, &TaskWorld<'_>, ExitCause),
    pub(crate) configure_clock: fn(&BehaviorInstanceHandle, BehaviorClock, u32, PausePolicy) -> Result<(), VmError>,
    pub(crate) set_paused: fn(&BehaviorInstanceHandle, bool) -> Result<(), VmError>,
    pub(crate) post_feedback: fn(&BehaviorInstanceHandle, ExecutionId, BehaviorOutcome) -> Result<(), FeedbackRejected>,
    pub(crate) bind_target: fn(&BehaviorInstanceHandle, NonZeroU32, Option<Entity>),
    pub(crate) state: fn(&BehaviorInstanceHandle) -> InstanceState,
    pub(crate) release: fn(BehaviorInstanceHandle),
}

type BindTasks =
    fn(WorldAccess<'_>, &BehaviorGraph, AssetTypeLookup<'_>) -> Result<NativeTaskBindings, NativeTaskBindError>;

impl Resource for BehaviorSeam {}

/// One operation of a brain's VM.
pub(crate) enum Operation<'a> {
    Tick(f32),
    Step {
        clock: BehaviorClock,
        step: u64,
        delta_time: f32,
    },
    ForceState {
        region: &'a str,
        state: &'a str,
    },
    Swap {
        graph: &'a BehaviorGraph,
        preserve_state: bool,
        tasks: NativeTaskBindings,
    },
    Reset,
    Stop(ExitCause),
    Submit(LeafResult),
    Continue,
}

/// Where an operation left the VM: what it yields to the brain, the revision
/// of the graph it runs, and the time its evaluation covers.
pub(crate) struct Progress {
    pub(crate) next: VmYield,
    pub(crate) revision: u64,
    pub(crate) delta_time: f32,
}

/// What a brain reports of its execution.
#[derive(Clone, Copy)]
pub(crate) struct InstanceState {
    pub(crate) revision: u64,
    pub(crate) status: LayerStatus,
    pub(crate) phase: ExecutionPhase,
    pub(crate) current: Option<StateId>,
    pub(crate) previous: Option<StateId>,
    pub(crate) paused: bool,
    pub(crate) tick_phase: u32,
    pub(crate) rejected_ticks: u32,
    pub(crate) dropped_feedback: u32,
}

impl BehaviorSeam {
    /// The seam of the image that owns the world: the instances it opens go
    /// into the `BehaviorRuntimeSet` of their entity.
    pub(crate) fn hosted() -> Self {
        Self {
            hold,
            let_go,
            ..Self::unhosted()
        }
    }

    /// The seam of a brain in a world without `BehaviorPlugin`, which has no
    /// set to hold its instance and no engine tasks.
    pub(crate) fn unhosted() -> Self {
        Self {
            bind,
            open,
            hold: |_, _| {},
            let_go: |_, _| {},
            run,
            cancel,
            end_tasks: |handle, world, cause| handle.lock().end_tasks(world, cause),
            configure_clock,
            set_paused,
            post_feedback: |handle, execution, outcome| handle.lock().vm_mut().post_feedback(execution, outcome),
            bind_target,
            state,
            release: drop,
        }
    }
}

fn bind(
    world: WorldAccess<'_>,
    graph: &BehaviorGraph,
    asset_type: AssetTypeLookup<'_>,
) -> Result<NativeTaskBindings, NativeTaskBindError> {
    let registered = world.resources().borrow::<NativeTaskSet>();
    registered
        .as_deref()
        .unwrap_or(&NativeTaskSet::default())
        .bind(graph, asset_type)
}

fn open(owner: BehaviorOwner, graph: &BehaviorGraph, tasks: NativeTaskBindings) -> BehaviorInstanceHandle {
    BehaviorInstanceHandle::new(BehaviorInstance::new(owner, BehaviorVm::new(graph.clone())).with_tasks(tasks))
}

/// Queues the entity's set to hold the instance, unless its brain is gone by
/// the time the command applies.
fn hold(handle: &BehaviorInstanceHandle, push: &dyn Fn(TaskCommand)) {
    let entity = handle.lock().owner().entity;
    let opened = handle.downgrade();
    push(Box::new(move |world| {
        if let Some(handle) = opened.upgrade() {
            BehaviorRuntimeSet::insert_on(world, entity, handle);
        }
    }));
}

fn let_go(handle: &BehaviorInstanceHandle, push: &dyn Fn(TaskCommand)) {
    let entity = handle.lock().owner().entity;
    let closed = handle.clone();
    push(Box::new(move |world| {
        BehaviorRuntimeSet::remove_on(world, entity, &closed);
    }));
}

fn run(handle: &BehaviorInstanceHandle, world: &TaskWorld<'_>, operation: Operation<'_>) -> Result<Progress, VmError> {
    let mut instance = handle.lock();
    let first = match operation {
        Operation::Tick(delta_time) => instance.vm_mut().begin_tick(delta_time),
        Operation::Step {
            clock,
            step,
            delta_time,
        } => instance.vm_mut().begin_step(clock, step, delta_time),
        Operation::ForceState { region, state } => instance.vm_mut().begin_force_state(region, state),
        Operation::Swap {
            graph,
            preserve_state,
            tasks,
        } => instance.begin_swap(graph.clone(), preserve_state, tasks),
        Operation::Reset => instance.vm_mut().begin_reset(),
        Operation::Stop(cause) => instance.vm_mut().begin_stop(cause),
        Operation::Submit(result) => instance.vm_mut().submit(result),
        Operation::Continue => instance.vm_mut().continue_event(),
    };
    let next = instance.drive(world, first)?;
    Ok(Progress {
        next,
        revision: instance.vm().graph_revision(),
        delta_time: instance.vm().evaluation_delta(),
    })
}

/// Gives up an operation that a panic or an error of the brain cut short. One
/// that finished has nothing to give up.
fn cancel(handle: &BehaviorInstanceHandle) {
    handle.lock().vm_mut().cancel_operation().ok();
}

fn configure_clock(
    handle: &BehaviorInstanceHandle,
    clock: BehaviorClock,
    tick_interval: u32,
    pause_policy: PausePolicy,
) -> Result<(), VmError> {
    let mut instance = handle.lock();
    let tick_phase = instance.owner().tick_phase(tick_interval);
    instance
        .vm_mut()
        .configure_clock(clock, tick_interval, tick_phase, pause_policy)
}

fn set_paused(handle: &BehaviorInstanceHandle, paused: bool) -> Result<(), VmError> {
    let mut instance = handle.lock();
    let vm = instance.vm_mut();
    if paused { vm.pause() } else { vm.resume() }
}

fn bind_target(handle: &BehaviorInstanceHandle, target: NonZeroU32, entity: Option<Entity>) {
    let mut instance = handle.lock();
    match entity {
        Some(entity) => instance.bind_target(target, entity),
        None => instance.unbind_target(target),
    }
}

fn state(handle: &BehaviorInstanceHandle) -> InstanceState {
    let instance = handle.lock();
    let vm = instance.vm();
    InstanceState {
        revision: vm.graph_revision(),
        status: vm.status(),
        phase: vm.phase(),
        current: vm.current_state(),
        previous: vm.previous_state(),
        paused: vm.is_paused(),
        tick_phase: vm.tick_phase(),
        rejected_ticks: vm.rejected_ticks(),
        dropped_feedback: vm.dropped_feedback(),
    }
}
