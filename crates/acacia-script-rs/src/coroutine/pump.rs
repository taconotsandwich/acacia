use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::task::{Context, Waker};

use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};

use crate::invoke::FrameTiming;
use crate::{NativeScriptRegistry, NativeScriptStates, ScriptSeams};

use super::batch;
use super::containment::guard;
use super::effects::DeferredEffects;
use super::store::{CoroutineFault, CoroutineStatus, CoroutineTask, Coroutines};
use super::system::{declared_entries, node_access, run_declared};
use super::world::{ServiceProgress, WorldService};

pub const MAX_POLLS_PER_TASK: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CoroutinePhase {
    #[default]
    Update,
    FixedUpdate,
    EndOfFrame,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct CoroutineTick {
    pub phase: CoroutinePhase,
    pub ordinal: u64,
    pub frame: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CoroutineFailure {
    pub entity: Entity,
    pub script: String,
    pub fault: CoroutineFault,
}

#[derive(Debug, Default)]
pub struct CoroutineReport {
    pub phase: CoroutinePhase,
    pub polls: usize,
    pub requests: usize,
    pub completed: usize,
    pub cancelled: usize,
    pub paused: usize,
    pub failures: Vec<CoroutineFailure>,
}

/// Drive the same ECS coroutine passes sequentially, including their command barriers.
/// Installed schedules run disjoint declared script types concurrently.
pub fn pump_coroutines(
    world: &mut World,
    registry: &NativeScriptRegistry,
    phase: CoroutinePhase,
) -> CoroutineReport {
    batch::prepare(world, registry, phase);
    let mut report = CoroutineReport {
        phase,
        ..CoroutineReport::default()
    };
    let mut effects = Vec::new();
    for entry in declared_entries(registry) {
        let mut pending = DeferredEffects::default();
        let next = run_declared(
            WorldAccess::from_world(world),
            registry,
            entry,
            &node_access(entry),
            &mut pending,
        );
        report.append(next);
        effects.push(pending);
    }
    for mut pending in effects {
        report.append(pending.flush(world, registry));
    }
    report.append(run_exclusive(world, registry));
    report
}

impl CoroutineReport {
    fn append(&mut self, other: Self) {
        self.polls += other.polls;
        self.requests += other.requests;
        self.completed += other.completed;
        self.cancelled += other.cancelled;
        self.paused += other.paused;
        self.failures.extend(other.failures);
    }
}

pub(super) fn run_exclusive(world: &mut World, registry: &NativeScriptRegistry) -> CoroutineReport {
    let (tick, tasks) = batch::take(WorldAccess::from_world(world), None);
    run_tasks(&mut WorldService::Exclusive(world), registry, tasks, tick)
}

pub(super) fn run_tasks(
    world: &mut WorldService<'_>,
    registry: &NativeScriptRegistry,
    tasks: Vec<(Entity, CoroutineTask)>,
    tick: CoroutineTick,
) -> CoroutineReport {
    let mut report = CoroutineReport {
        phase: tick.phase,
        ..CoroutineReport::default()
    };
    let timing = FrameTiming::read_cell(world.view());
    let seams = registry.seams();
    for (entity, mut task) in tasks {
        task.slot().set_tick(tick);
        let result =
            guard(|| run_task(world, &seams, entity, &mut task, tick, timing, &mut report));
        let retained = match result {
            Ok(Ok(retained)) => retained,
            Ok(Err(fault)) => {
                task.fault(fault);
                false
            }
            Err(_) => {
                task.fault(CoroutineFault::Panicked);
                false
            }
        };
        let handle = task.handle().clone();
        let owner = task.owner();
        if let Some(store) = world
            .view()
            .get_component::<Coroutines>(entity)
            .filter(|_| retained)
        {
            store.restore_tasks(vec![task]);
        } else {
            drop(task);
        }
        match handle.status() {
            CoroutineStatus::Completed => report.completed += 1,
            CoroutineStatus::Cancelled => report.cancelled += 1,
            CoroutineStatus::Faulted(fault) => {
                record_fault(registry, entity, owner, fault, &mut report)
            }
            CoroutineStatus::Running => {}
        }
    }
    report
}

fn run_task(
    world: &mut WorldService<'_>,
    seams: &ScriptSeams,
    entity: Entity,
    task: &mut CoroutineTask,
    tick: CoroutineTick,
    timing: FrameTiming,
    report: &mut CoroutineReport,
) -> Result<bool, CoroutineFault> {
    let waker = Waker::from(task.slot().schedule.clone());
    let mut context = Context::from_waker(&waker);
    for _ in 0..MAX_POLLS_PER_TASK {
        if task.handle().is_finished() || !world.view().has_component_by_id(entity, task.owner()) {
            return Ok(false);
        }
        let enabled = world
            .view()
            .get_resource::<NativeScriptStates>()
            .is_none_or(|states| states.is_enabled(entity, task.owner()));
        if !enabled || !world.is_active(entity) {
            task.slot().schedule.notify();
            report.paused += 1;
            return Ok(true);
        }
        report.polls += 1;
        if task.poll(&mut context).is_ready() {
            return Ok(false);
        }
        match world.service(entity, task, tick, timing, seams) {
            ServiceProgress::Idle => return Ok(true),
            ServiceProgress::Barrier => {
                report.requests += 1;
                return Ok(true);
            }
            ServiceProgress::Serviced => report.requests += 1,
        }
    }
    Err(CoroutineFault::PollBudgetExceeded)
}

pub(super) fn record_fault(
    registry: &NativeScriptRegistry,
    entity: Entity,
    owner: ComponentTypeId,
    fault: CoroutineFault,
    report: &mut CoroutineReport,
) {
    let script = registry
        .iter()
        .find(|entry| entry.component_type_id() == Some(owner))
        .map_or("unknown script", |entry| entry.name().as_str())
        .to_string();
    report.failures.push(CoroutineFailure {
        entity,
        script,
        fault,
    });
}

#[cfg(test)]
#[path = "../tests/coroutine/pump.rs"]
mod tests;
