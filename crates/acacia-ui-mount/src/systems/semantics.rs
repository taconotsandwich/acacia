//! Keeping every canvas's semantic tree current.
//!
//! The pass runs after layout has settled, so the bounds it reads are the ones
//! the player is about to see, and it derives only for a canvas that said it
//! changed. It is the only place `SEMANTICS_DIRTY` is cleared.

use acacia_ecs::World;

use crate::mounted::UiDocumentStore;

/// Derive the semantic tree again for every canvas whose mounted state moved.
pub fn ui_semantics_system(world: &mut World) {
    let Some(mut store) = world.resources().borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_, state) in store.iter_mut() {
        state.refresh_semantics();
    }
}
