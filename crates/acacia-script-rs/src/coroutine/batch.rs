use super::pump::{CoroutinePhase, CoroutineTick};
use super::store::{CoroutineTask, Coroutines};
use super::CoroutineScheduling;
use crate::{NativeScriptRegistry, TimeResource};
use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, Resource, World, WorldAccess};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

type Tasks = Vec<(Entity, CoroutineTask)>;
#[derive(Default)]
pub(super) struct CoroutineBatch {
    tick: CoroutineTick,
    next_task: u64,
    groups: Mutex<BTreeMap<Option<ComponentTypeId>, Tasks>>,
}
impl Resource for CoroutineBatch {}

/// Advance wait/lifecycle records, then freeze runnable admission before workers.
pub(super) fn prepare(world: &mut World, registry: &NativeScriptRegistry, phase: CoroutinePhase) {
    if world.get_resource::<CoroutineBatch>().is_none() {
        world.insert_resource(CoroutineBatch::default());
    }
    if world.get_resource::<CoroutineScheduling>().is_none() {
        world.insert_resource(CoroutineScheduling::default());
    }
    let (frame, delta) = world
        .get_resource::<TimeResource>()
        .map_or((0, 0.0), |time| (time.frame_count, time.delta_time));
    let batch = world.get_resource_mut::<CoroutineBatch>().unwrap();
    assert!(
        batch.groups.get_mut().is_empty(),
        "previous coroutine batch was not consumed"
    );
    batch.tick = CoroutineTick {
        phase,
        frame,
        ordinal: batch
            .tick
            .ordinal
            .checked_add(1)
            .expect("coroutine tick exhausted"),
    };
    let tick = batch.tick;
    world
        .get_resource::<CoroutineScheduling>()
        .unwrap()
        .advance(WorldAccess::from_shared(world), tick, delta);
    let entities: Vec<_> = world
        .archetypes()
        .tables_iter()
        .filter(|table| table.has_component(ComponentTypeId::of::<Coroutines>()))
        .flat_map(|table| table.entities().iter().copied())
        .collect();
    let mut tasks: Tasks = entities
        .into_iter()
        .flat_map(|entity| {
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .take_runnable_tasks()
                .into_iter()
                .map(move |task| (entity, task))
        })
        .collect();
    tasks.sort_by_key(|(entity, task)| {
        let entry = registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(task.owner()));
        let order = entry.map_or((0, 0), |entry| (entry.execution_order(), entry.type_id().0));
        (order, entity.index(), entity.generation(), task.sequence())
    });
    let mut next_task = world.get_resource::<CoroutineBatch>().unwrap().next_task;
    let scheduling = world.get_resource::<CoroutineScheduling>().unwrap();
    for (entity, task) in &mut tasks {
        if task.admission.is_none() {
            task.admission = Some(next_task);
            scheduling.admit(
                *entity,
                task.owner(),
                next_task,
                task.handle().clone(),
                task.slot().schedule.clone(),
            );
            next_task = next_task
                .checked_add(1)
                .expect("coroutine admission exhausted");
        }
    }
    tasks.sort_by_key(|(_, task)| task.admission);
    drop(scheduling);
    let batch = world.get_resource_mut::<CoroutineBatch>().unwrap();
    batch.next_task = next_task;
    for (entity, task) in tasks {
        let declared = registry.iter().any(|entry| {
            entry.component_type_id() == Some(task.owner()) && entry.resolved_access().is_some()
        });
        batch
            .groups
            .get_mut()
            .entry(declared.then_some(task.owner()))
            .or_default()
            .push((entity, task));
    }
}
pub(super) fn take(
    world: WorldAccess<'_>,
    owner: Option<ComponentTypeId>,
) -> (CoroutineTick, Tasks) {
    let batch = world
        .get_resource::<CoroutineBatch>()
        .expect("coroutine preparation must run first");
    let tasks = batch.groups.lock().remove(&owner).unwrap_or_default();
    (batch.tick, tasks)
}
