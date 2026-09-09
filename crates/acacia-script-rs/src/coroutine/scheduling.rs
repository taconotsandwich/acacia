use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::{ComponentTypeId, Disabled, DisabledByParent, Entity, Resource, WorldAccess};

use super::pump::CoroutineTick;
use super::store::{CoroutineFault, CoroutineHandle, CoroutineStatus};
use super::wait_state::{TaskSchedule, WaitSnapshot};
use crate::NativeScriptStates;

struct Row {
    entity: Entity,
    owner: ComponentTypeId,
    admission: u64,
    handle: CoroutineHandle,
    schedule: Arc<TaskSchedule>,
}

/// ECS-owned scheduling records. Future payloads remain in the owner's Coroutines
/// component. Rows are admitted and retired at phase boundaries.
#[derive(Default)]
pub struct CoroutineScheduling {
    rows: Mutex<Vec<Row>>,
}
impl Resource for CoroutineScheduling {}

pub struct CoroutineSnapshot {
    pub entity: Entity,
    pub owner: ComponentTypeId,
    pub admission: u64,
    pub status: CoroutineStatus,
    pub active: bool,
    pub ready: bool,
    pub waits: Vec<WaitSnapshot>,
}

impl CoroutineScheduling {
    pub fn snapshots(&self) -> Vec<CoroutineSnapshot> {
        self.rows
            .lock()
            .iter()
            .map(|row| CoroutineSnapshot {
                entity: row.entity,
                owner: row.owner,
                admission: row.admission,
                status: row.handle.status(),
                active: row.schedule.active.load(Ordering::Acquire),
                ready: row.schedule.is_ready(),
                waits: row.schedule.snapshots(),
            })
            .collect()
    }

    pub(super) fn admit(
        &self,
        entity: Entity,
        owner: ComponentTypeId,
        admission: u64,
        handle: CoroutineHandle,
        schedule: Arc<TaskSchedule>,
    ) {
        self.rows.lock().push(Row {
            entity,
            owner,
            admission,
            handle,
            schedule,
        });
    }

    pub(super) fn advance(&self, world: WorldAccess<'_>, tick: CoroutineTick, delta: f32) {
        let mut wakes = Vec::new();
        self.rows.lock().retain(|row| {
            if !world.is_alive(row.entity) || !world.has_component_by_id(row.entity, row.owner) {
                row.handle.cancel();
            }
            if row.handle.is_finished() {
                return false;
            }
            let active = !world.has_component_by_id(row.entity, ComponentTypeId::of::<Disabled>())
                && !world
                    .get_component::<DisabledByParent>(row.entity)
                    .is_some_and(|gate| gate.0)
                && world
                    .get_resource::<NativeScriptStates>()
                    .is_none_or(|states| states.is_enabled(row.entity, row.owner));
            if !row
                .schedule
                .advance(tick, delta, active, &row.handle, &mut wakes)
            {
                row.handle.fault(CoroutineFault::Panicked);
            }
            true
        });
        for (handle, waker) in wakes {
            if super::containment::guard(|| waker.wake()).is_err() {
                handle.fault(CoroutineFault::Panicked);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/coroutine/scheduling.rs"]
mod tests;
