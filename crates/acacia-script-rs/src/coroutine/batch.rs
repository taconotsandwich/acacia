use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Entity, Resource, World, WorldAccess};

use crate::{NativeScriptRegistry, TimeResource};

use super::pump::{CoroutinePhase, CoroutineTick};
use super::store::{CoroutineTask, Coroutines};

type Tasks = Vec<(Entity, CoroutineTask)>;

#[derive(Default)]
pub(super) struct CoroutineBatch {
    tick: CoroutineTick,
    next_task: u64,
    groups: Mutex<BTreeMap<Option<ComponentTypeId>, Tasks>>,
}

impl Resource for CoroutineBatch {}

/// Freeze admission before any worker polls, so worker order cannot admit children.
pub(super) fn prepare(world: &mut World, registry: &NativeScriptRegistry, phase: CoroutinePhase) {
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
                .expect("selected the coroutine column")
                .take_tasks()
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
    let frame = world
        .get_resource::<TimeResource>()
        .map_or(0, |time| time.frame_count);
    if world.get_resource::<CoroutineBatch>().is_none() {
        world.insert_resource(CoroutineBatch::default());
    }
    let batch = world
        .get_resource_mut::<CoroutineBatch>()
        .expect("batch installed");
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
    for (_, task) in &mut tasks {
        if task.admission.is_none() {
            task.admission = Some(batch.next_task);
            batch.next_task = batch
                .next_task
                .checked_add(1)
                .expect("coroutine admission exhausted");
        }
    }
    tasks.sort_by_key(|(_, task)| task.admission);
    for (entity, task) in tasks {
        let declared = registry.iter().any(|entry| {
            entry.component_type_id() == Some(task.owner()) && entry.resolved_access().is_some()
        });
        let group = declared.then_some(task.owner());
        batch
            .groups
            .get_mut()
            .entry(group)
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
