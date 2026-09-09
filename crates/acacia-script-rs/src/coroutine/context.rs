use acacia_ecs::Entity;

use super::slot::WorldRequestSlot;

/// Owned coroutine capabilities; all world borrows belong to the servicing pump.
#[derive(Clone)]
pub struct CoroutineContext {
    pub(super) entity: Entity,
    pub(super) slot: WorldRequestSlot,
}

impl CoroutineContext {
    pub fn entity(&self) -> Entity {
        self.entity
    }
}
