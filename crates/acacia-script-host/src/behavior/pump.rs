use super::containment::guard;
use super::effects::DeferredEffects;
use super::store::{BehaviorFault, BehaviorStatus, BehaviorTask, Behaviors, WaitRecord};
use super::system::{declared_entries, node_access, run_declared};
use super::world::WorldService;
use super::{BehaviorStep, WaitCondition, batch};
use crate::invoke::FrameTiming;
use crate::{ctx::ScriptSeams, registry::NativeScriptRegistry};
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

pub const MAX_STEPS_PER_TASK: usize = 64;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BehaviorPhase {
    #[default]
    Update,
    FixedUpdate,
    EndOfFrame,
}
#[derive(Clone, Copy, Default)]
pub(crate) struct BehaviorTick {
    pub phase: BehaviorPhase,
    pub frame: u64,
    pub ordinal: u64,
}
#[derive(Debug, PartialEq, Eq)]
pub struct BehaviorFailure {
    pub entity: Entity,
    pub script: String,
    pub fault: BehaviorFault,
}
#[derive(Debug, Default)]
pub struct BehaviorReport {
    pub phase: BehaviorPhase,
    pub steps: usize,
    pub completed: usize,
    pub cancelled: usize,
    pub paused: usize,
    pub failures: Vec<BehaviorFailure>,
}

pub fn pump_behaviors(world: &mut World, registry: &NativeScriptRegistry, phase: BehaviorPhase) -> BehaviorReport {
    batch::prepare(world, registry, phase);
    let mut report = BehaviorReport {
        phase,
        ..Default::default()
    };
    let mut effects = Vec::new();
    for entry in declared_entries(registry) {
        let mut pending = DeferredEffects::default();
        report.append(run_declared(
            WorldAccess::from_world(world),
            registry,
            entry,
            &node_access(entry),
            &mut pending,
        ));
        effects.push(pending);
    }
    for mut pending in effects {
        report.append(pending.flush(world, registry));
    }
    report.append(run_exclusive(world, registry));
    report
}
impl BehaviorReport {
    fn append(&mut self, other: Self) {
        self.steps += other.steps;
        self.completed += other.completed;
        self.cancelled += other.cancelled;
        self.paused += other.paused;
        self.failures.extend(other.failures);
    }
}
pub(super) fn run_exclusive(world: &mut World, registry: &NativeScriptRegistry) -> BehaviorReport {
    let (tick, tasks) = batch::take(WorldAccess::from_world(world), None);
    run_tasks(&mut WorldService::Exclusive(world), registry, tasks, tick)
}
pub(super) fn run_tasks(
    world: &mut WorldService<'_>,
    registry: &NativeScriptRegistry,
    tasks: Vec<(Entity, BehaviorTask)>,
    tick: BehaviorTick,
) -> BehaviorReport {
    let mut report = BehaviorReport {
        phase: tick.phase,
        ..Default::default()
    };
    let timing = FrameTiming::read_cell(world.view());
    let seams = registry.seams();
    for (entity, mut task) in tasks {
        let result = guard(|| run_task(world, registry, &seams, entity, &mut task, tick, timing, &mut report));
        match result {
            Ok(Ok(())) => {}
            Ok(Err(fault)) => task.handle.fault(fault),
            Err(_) => task.handle.fault(BehaviorFault::Panicked),
        }
        let owner = task.owner;
        let handle = task.handle.clone();
        match world.view().get_component::<Behaviors>(entity) {
            Some(store) => {
                store.restore(task);
            }
            _ => {
                drop(task);
            }
        }
        match handle.status() {
            BehaviorStatus::Completed => report.completed += 1,
            BehaviorStatus::Cancelled => report.cancelled += 1,
            BehaviorStatus::Faulted(fault) => record_fault(registry, entity, owner, fault, &mut report),
            BehaviorStatus::Running => {}
        }
    }
    report
}
#[allow(clippy::too_many_arguments)]
#[expect(clippy::disallowed_methods, reason = "the script lifecycle owns script enable state")]
fn run_task(
    world: &mut WorldService<'_>,
    registry: &NativeScriptRegistry,
    seams: &ScriptSeams,
    entity: Entity,
    task: &mut BehaviorTask,
    tick: BehaviorTick,
    timing: FrameTiming,
    report: &mut BehaviorReport,
) -> Result<(), BehaviorFault> {
    for _ in 0..MAX_STEPS_PER_TASK {
        if task.handle.is_finished() {
            return Ok(());
        }
        if !world.view().has_component_by_id(entity, task.owner) {
            task.handle.cancel();
            return Ok(());
        }
        if !world.is_active(entity) || !world.view().world().is_instance_enabled_by_id(entity, task.owner, 0) {
            task.ready = task.wait.is_none();
            report.paused += 1;
            return Ok(());
        }
        if let Some(wait) = &mut task.wait
            && let WaitCondition::Predicate(predicate) = &wait.condition
        {
            if !world.check_predicate(entity, task.owner, predicate, timing, seams)? {
                wait.last_frame = tick.frame;
                task.ready = false;
                return Ok(());
            }
            task.wait = None;
        }
        let thunk = registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(task.owner))
            .and_then(|entry| entry.behavior())
            .ok_or(BehaviorFault::MissingImplementation)?;
        task.ready = false;
        report.steps += 1;
        let (step, barrier) = world.resume(entity, task, thunk, timing, seams)?;
        match step {
            BehaviorStep::Complete => {
                task.handle.complete();
                return Ok(());
            }
            BehaviorStep::Wait(WaitCondition::Predicate(predicate)) => {
                if world.check_predicate(entity, task.owner, &predicate, timing, seams)? {
                    task.ready = true;
                    if barrier {
                        return Ok(());
                    }
                } else {
                    task.wait = Some(WaitRecord::new(WaitCondition::Predicate(predicate), tick));
                    return Ok(());
                }
            }
            BehaviorStep::Wait(condition) => {
                task.wait = Some(WaitRecord::new(condition, tick));
                return Ok(());
            }
            BehaviorStep::Instantiate(prototype) => {
                world.instantiate(entity, task, prototype, timing, seams);
                return Ok(());
            }
            BehaviorStep::Continue => {
                task.ready = true;
                if barrier {
                    return Ok(());
                }
            }
        }
    }
    Err(BehaviorFault::StepBudgetExceeded)
}
pub(super) fn record_fault(
    registry: &NativeScriptRegistry,
    entity: Entity,
    owner: ComponentTypeId,
    fault: BehaviorFault,
    report: &mut BehaviorReport,
) {
    let script = registry
        .iter()
        .find(|entry| entry.component_type_id() == Some(owner))
        .map_or("unknown script", |entry| entry.name().as_str())
        .to_string();
    report.failures.push(BehaviorFailure { entity, script, fault });
}
