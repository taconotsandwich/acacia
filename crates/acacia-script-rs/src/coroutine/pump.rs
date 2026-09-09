use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::task::{Context, Waker};

use acacia_core::__private::panic::AssertUnwindSafe;
use acacia_ecs::{Entity, Resource, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, DeferredWorldScope};

use crate::invoke::FrameTiming;
use crate::{NativeScriptRegistry, NativeScriptStates, ScriptCtx, ScriptSeams};

use super::store::{CoroutineFault, CoroutineStatus, CoroutineTask, Coroutines};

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

#[derive(Default)]
struct Admissions {
    next_task: u64,
    next_tick: u64,
}

impl Resource for Admissions {}

/// Run cooperative tasks in admission order, borrowing the world only to service requests.
pub fn pump_coroutines(
    world: &mut World,
    registry: &NativeScriptRegistry,
    phase: CoroutinePhase,
) -> CoroutineReport {
    let mut report = CoroutineReport {
        phase,
        ..CoroutineReport::default()
    };
    let tasks = collect_tasks(world, registry);
    let ordinal = {
        let admissions = world
            .get_resource_mut::<Admissions>()
            .expect("admissions installed");
        admissions.next_tick = admissions
            .next_tick
            .checked_add(1)
            .expect("coroutine tick exhausted");
        admissions.next_tick
    };
    let tick = CoroutineTick {
        phase,
        ordinal,
        frame: world
            .get_resource::<crate::TimeResource>()
            .map_or(0, |time| time.frame_count),
    };
    let timing = FrameTiming::read(world);
    let seams = registry.seams();
    for (entity, mut task) in tasks {
        task.slot().set_tick(tick);
        let result = acacia_core::__private::panic::catch_unwind(AssertUnwindSafe(|| {
            run_task(world, &seams, entity, &mut task, timing, &mut report)
        }));
        let retained = match result {
            Ok(Ok(retained)) => retained,
            Ok(Err(fault)) => {
                record_fault(registry, entity, &task, fault, &mut report);
                false
            }
            Err(_) => {
                record_fault(
                    registry,
                    entity,
                    &task,
                    CoroutineFault::Panicked,
                    &mut report,
                );
                false
            }
        };
        if retained {
            if let Some(store) = world.get_component::<Coroutines>(entity) {
                store.restore_tasks(vec![task]);
            }
        }
    }
    report
}

fn collect_tasks(
    world: &mut World,
    registry: &NativeScriptRegistry,
) -> Vec<(Entity, CoroutineTask)> {
    let mut tasks: Vec<_> = world
        .all_entities()
        .flat_map(|entity| {
            world
                .get_component::<Coroutines>(entity)
                .map(|store| store.take_tasks())
                .unwrap_or_default()
                .into_iter()
                .map(move |task| (entity, task))
        })
        .collect();
    // Worker completion order never decides admission order. Within one boundary,
    // use the same script ordering as callback dispatch, then entity and local FIFO.
    tasks.sort_by_key(|(entity, task)| {
        let entry = registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(task.owner()));
        let order = entry.map_or((0, 0), |entry| (entry.execution_order(), entry.type_id().0));
        (order, entity.index(), entity.generation(), task.sequence())
    });
    if world.get_resource::<Admissions>().is_none() {
        world.insert_resource(Admissions::default());
    }
    let admissions = world
        .get_resource_mut::<Admissions>()
        .expect("admissions installed");
    for (_, task) in &mut tasks {
        if task.admission.is_none() {
            task.admission = Some(admissions.next_task);
            admissions.next_task = admissions
                .next_task
                .checked_add(1)
                .expect("coroutine admission exhausted");
        }
    }
    tasks.sort_by_key(|(_, task)| task.admission);
    tasks
}

fn run_task(
    world: &mut World,
    seams: &ScriptSeams,
    entity: Entity,
    task: &mut CoroutineTask,
    timing: FrameTiming,
    report: &mut CoroutineReport,
) -> Result<bool, CoroutineFault> {
    let mut context = Context::from_waker(Waker::noop());
    for _ in 0..MAX_POLLS_PER_TASK {
        if task.handle().is_finished() || !world.has_component_by_id(entity, task.owner()) {
            report.cancelled += 1;
            return Ok(false);
        }
        let enabled = world
            .get_resource::<NativeScriptStates>()
            .is_none_or(|states| states.is_enabled(entity, task.owner()));
        if !enabled || !world.is_active_in_hierarchy(entity) {
            report.paused += 1;
            return Ok(true);
        }
        report.polls += 1;
        if task.poll(&mut context).is_ready() {
            if task.handle().status() == CoroutineStatus::Completed {
                report.completed += 1;
            } else {
                report.cancelled += 1;
            }
            return Ok(false);
        }
        let mut scope = DeferredWorldScope::enter(world);
        let mut script_context = ScriptCtx::new(
            entity,
            timing.delta_time,
            timing.fixed_delta_time,
            timing.elapsed,
            WorldAccess::from_shared(scope.world()),
            seams,
        )
        .for_coroutine(task.owner());
        let serviced = task.slot().service(&mut script_context);
        drop(script_context);
        scope.commit();
        script_commands::flush_core_commands(world);
        if !serviced {
            return Ok(true);
        }
        report.requests += 1;
    }
    Err(CoroutineFault::PollBudgetExceeded)
}

fn record_fault(
    registry: &NativeScriptRegistry,
    entity: Entity,
    task: &CoroutineTask,
    fault: CoroutineFault,
    report: &mut CoroutineReport,
) {
    task.fault(fault);
    let script = registry
        .iter()
        .find(|entry| entry.component_type_id() == Some(task.owner()))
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
