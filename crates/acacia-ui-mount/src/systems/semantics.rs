//! Keeping every canvas's semantic tree current.

use acacia_ecs::World;

use crate::mounted::UIDocumentStore;

pub fn ui_semantics_system(world: &mut World) {
    UIDocumentStore::for_each_instance_mut(world, |world, _, state| {
        state.refresh_semantics(world);
    });
}
