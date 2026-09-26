use super::pump::{BehaviorPhase, BehaviorTick};
use super::store::{BehaviorTask, Behaviors};
use crate::{NativeScriptRegistry, TimeResource};
use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, IncludeInactive, Resource, World, WorldAccess};
use alloc::{collections::BTreeMap, vec::Vec};
type Tasks = Vec<(Entity, BehaviorTask)>;

#[derive(Default)]
pub(super) struct BehaviorBatch {
    tick: BehaviorTick,
    next_task: u64,
    groups: Mutex<BTreeMap<Option<ComponentTypeId>, Tasks>>,
}
impl Resource for BehaviorBatch {}

pub(super) fn prepare(world: &mut World, registry: &NativeScriptRegistry, phase: BehaviorPhase) {
    if world.get_resource::<BehaviorBatch>().is_none() {
        world.insert_resource(BehaviorBatch::default());
    }
    let (frame, delta) = world
        .get_resource::<TimeResource>()
        .map_or((0, 0.0), |time| (time.frame_count, time.delta_time));
    let batch = world.get_resource_mut::<BehaviorBatch>().unwrap();
    assert!(
        batch.groups.get_mut().is_empty(),
        "previous behavior batch was not consumed"
    );
    batch.tick = BehaviorTick {
        phase,
        frame,
        ordinal: batch
            .tick
            .ordinal
            .checked_add(1)
            .expect("behavior tick exhausted"),
    };
    let tick = batch.tick;
    let entities: Vec<_> = world
        .archetypes()
        .tables(IncludeInactive)
        .filter(|table| table.has_component(ComponentTypeId::of::<Behaviors>()))
        .flat_map(|table| table.rows(IncludeInactive).map(|(_, entity)| entity))
        .collect();
    let cell = WorldAccess::from_shared(world);
    let mut tasks: Tasks = entities
        .into_iter()
        .flat_map(|entity| {
            world
                .get_component::<Behaviors>(entity)
                .unwrap()
                .prepare(cell, entity, tick, delta)
                .into_iter()
                .map(move |task| (entity, task))
        })
        .collect();
    tasks.sort_by_key(|(entity, task)| {
        let entry = registry
            .iter()
            .find(|entry| entry.component_type_id() == Some(task.owner));
        let order = entry.map_or((0, 0), |entry| (entry.execution_order(), entry.type_id().0));
        (order, entity.index(), entity.generation(), task.sequence)
    });
    let batch = world.get_resource_mut::<BehaviorBatch>().unwrap();
    for (_, task) in &mut tasks {
        if task.admission.is_none() {
            task.admission = Some(batch.next_task);
            batch.next_task = batch
                .next_task
                .checked_add(1)
                .expect("behavior admission exhausted");
        }
    }
    tasks.sort_by_key(|(_, task)| task.admission);
    for (entity, task) in tasks {
        let declared = registry.iter().any(|entry| {
            entry.component_type_id() == Some(task.owner) && entry.resolved_access().is_some()
        });
        batch
            .groups
            .get_mut()
            .entry(declared.then_some(task.owner))
            .or_default()
            .push((entity, task));
    }
}
pub(super) fn take(
    world: WorldAccess<'_>,
    owner: Option<ComponentTypeId>,
) -> (BehaviorTick, Tasks) {
    let batch = world
        .get_resource::<BehaviorBatch>()
        .expect("behavior preparation must run first");
    let tasks = batch.groups.lock().remove(&owner).unwrap_or_default();
    (batch.tick, tasks)
}
